# LS-7 M2 写腿取证工具（references 域）

口径：`docs/programdb/design/l2-slice-references-design.md` §4.4（判据八条 §4.4.1、W1–W9 §4.4.3、两腿
阶段 A/B/C §4.4.4、拒绝 token §4.4.5、负键 §4.4.8）。产品零改动：本目录只有取证工具，不碰
`Ghidra/` 下任何文件。

结构先例：`docs/programdb/tools/ls6-m2/`（`FunctionWritePayload.java` + `run-ls6-function-writepair.sh`）、
`docs/programdb/tools/ls7-m1/`（M1 只读两腿 + `ReferencesInvariantProbe.java`）。

## 文件

| 文件 | 作用 |
|---|---|
| `ReferencesWritePayload.java` | 三态脚本：`stage-a`（开关关，建库）、`stage-b`（开关按腿，行写/行删）、`stage-c`（只读计数） |
| `ls7-m2-expectations.json` | **期望值的唯一来源**：每条操作的 `rowWrites`/`rowDeletes`/拒绝次数，每张表（含 `#0`）的期望 count |
| `run-ls7-references-writepair.sh` | 两腿编排 + 判据八条落成 fatal + `store-manifest.json`/`source-hashes.json`/`wiring-counts.txt`/`report.md` |
| `smoke-ls7-m2-tools.sh` | 桩件冒烟：用假 headless/假 dbdump 覆盖各 fatal 分支的退出码（不接触真库） |

## 运行

```bash
TAG=npp \
SOURCE_PROJECT=/data/evidence/ls7-m1/npp/project \
PROGRAM=npp.exe \
EVIDENCE=/data/evidence/ls7-m2/npp \
HEADLESS=/data/tools/ghidra_12.3/support/analyzeHeadless \
DBDUMP=/data/tools/ghidra-native/target/release/dbdump \
DLL=/data/tools/ghidra-native/target/release/libghidra_native_db.so \
SCRIPTS=$PWD/docs/programdb/tools/ls7-m2 \
TABLE_SCRIPTS=$PWD/Ghidra/Framework/DB/ghidra_scripts \
PROBE_SCRIPTS=$PWD/docs/programdb/tools/ls7-m1 \
  bash docs/programdb/tools/ls7-m2/run-ls7-references-writepair.sh
```

`PROJECT_NAME` 默认 `ls7-m1`（复用 M1 的 `-noanalysis` 导入，与 LS-6 M2 复用 `ls6-m1` 同理）。
`SOURCE_PROJECT` 必须未被改动：FROM REFS / TO REFS 的**期望写后 count** 由源库 `dbdump --list`
行数加固定增量算出，不取负载自己报的数。

退出码：`0` 全判据成立；`1` FAIL；`3` ENV-GAP（缺 headless/dbdump/DLL/脚本时先短路，不跑腿）。

## 两腿与阶段

每腿一份独立工程副本。阶段 A 与 B 在**同一次可写趟、同一个进程**内按 §4.4.4 表的顺序执行，趟末由
headless 落盘一次（脚本内不 `save()`，不用 `saveAs`）；阶段 C 及所有读回/digest/verify 都是只读趟。

| 阶段 | 开关 | 内容 |
|---|---|---|
| A | 两腿都关（脚本强制 off） | 建库：from 侧 1699 / 1700 / 1701 三张列表、to 侧 1700 一张、一条待搬迁引用、1700 个外部入口（FROM REFS 键 −2） |
| B | 恢复启动值（java 关 / native 开） | 行写、行删、删到空、`removeAllReferencesFrom`、`moveAddressRange`、负键表自身增删 |
| C | 同腿 | `getRecordCount` 逐表、动态表首/末行键、`Ref Data` NULL/blob 普查 |

建表不准放在计数阶段：行编解码与存储形态在 `NativeTableStorage` 构造时定死（§4.4.4），所以阶段 A
恒关开关，阶段 B 才按腿开。开关只做归类与取证，不改行为——两腿 digest 必须逐字节同。

开关切换的作用域只在负载脚本的 `write()` 内（A 强制 `false`，B 恢复本 JVM 启动值，`finally` 里再恢复
一次）。`ReferenceNativeRowSwitch.isEnabled()` 是每次调用读属性，所以边界上翻转即时生效；若将来产品
改成类初始化缓存，阶段 B 会报 0 而判据 3 FAIL——失败关闭，不会静默通过。

## 负载与 W1–W9 对照

| 步骤 | 操作（public API） | 覆盖 | 期望 writes / deletes |
|---|---|---|---|
| B1 | `addMemoryReference`（两侧都是新小列表） | W1+W3 | 2 / 0 |
| B2 | `delete(ref)`（两侧删空） | W2+W4 | 0 / 2 |
| B3a/B3b | 同一小列表再建两条（第二条走行体更新） | W1+W3 / W8 | 2 / 0、2 / 0 |
| B3c | `updateRefType`（主行两侧回写） | W8 | 2 / 0 |
| B4 | 大列表追加一行（1700 行基础） | W5 + 主行 | 3 / 0 |
| B5 | 大列表删一行（非末行） | W6 + 主行，另 W4 | 1 / 2 |
| B6 | 1701 行逐条删到空（末条进 W7） | W6→W7→W2，另 W4×N | 1700 / 3403 |
| B7 | `removeAllReferencesFrom`（1700 行） | W7（`deleteAll` 有行）+ W2，另 W4×N | 0 / 1702 |
| B8 | `moveAddressRange`（1 字节、单引用） | W9→W2 + W4 + W1 + W3 | 2 / 2 |
| B9 | `addExternalEntryPoint`（负键表追加） | W5 + 主行 + W3 | 3 / 0 |
| B10 | `removeExternalEntryPoint`（负键表删行） | W6 + 主行 + W4 | 1 / 2 |
| 合计 | | | **1718 / 5113** |

B6 的末条与其余 1700 条不是同一个形状（末条 3 删 0 写），脚本逐条核对“前 N−1 条同形、末条另一形”，
再报总量，避免把平均值当判据：

```
UNIFORM id=B6 n=1701 uniform=true stepWrites=1 stepDeletes=2 lastWrites=0 lastDeletes=3
```

`Ref Data` 为 NULL 的主行：阶段 A 转成大列表的三张 from 侧列表与 to 侧大列表，主行都是
`Ref Data = NULL` + 动态表；阶段 C 的 `REFDATA` 与 M1 探针的 `FORM … null=/paired=` 一起证明
NULL 主行都配对到动态表侧，没有折成“空表”。

负键：`Address.EXT_FROM_ADDRESS` 的键是 −2，动态表名是 16 位位模式 `fffffffffffffffe`
（`Long.toHexString`）。工具全程按**字符串**比较表名，没有任何 `key >= 0` 守卫，也没有把 −1 当
“无键”哨兵（§4.4.8）。阶段 C 另记 `DYNKEY slot=dyn_neg first=… last=…`，供 M3 核对“行键从 0 起”
的实际表现（本波不断言具体值）。

**负键表的期望是「源库基线 + 构造增量」，不是固定值。** 源库本来就带 `EXT_FROM_ADDRESS` 的既有引用
（npp 1 条，node 7629 条 = DA231 M1 记的源表行数），所以阶段 A 在**任何写之前**先读该键的主行并记
`BASE key=fffffffffffffffe present=… refs=… dynRows=… rowNew=…`；之后的期望一律
`refs + 1700`（B9/B10 净 0），主表、`#0`、阶段 A 的 `BOUNDARY` 三处都用这个值判。表若源库就有，
则记 `PREEXISTING`（不进 oracle 的“构造新增”分母）。

**FROM REFS 的阶段 A 增量也是推出来的**：4 个锚点（F_SMALL/F_1700/F_1701/F_MOVE）+ 1700 条 to 侧
from 地址 = 1704；只有当源库没有 −2 主行时才 +1（`rowNew=1`）。所以 `stage_a_delta` 实测 1704 与模型
1704 一致，而“1705”是把 −2 主行误当成新建行。三处对账：

```
BASE   key=… present=1 refs=1 … rowNew=0        ← 写前读源库
AFTER-A table=FROM_REFS rows=… delta=1704 model=1704 match=1
ACCT   from_delta=1704 from_model=1704 to_delta=6802 to_model=6802 negRowNew=0 acctMatches=1
```

此外 1700 条 to 侧 from 地址逐个核对 `refs==1`（`MERGE … mismatches=0`），所以“某条构造悄悄并到已有行”
不会被总量掩盖。

**锚点按槽的语义选方向**：`ANCHOR` 行带 `dir=`，四个 from 侧槽（`dyn_from_small`/`dyn_from_1700`/
`dyn_from_1701`/`move`）用 `getReferencesFrom`，`dyn_to_big` 是 1700 条引用的 **to 侧目标**，必须用
`getReferencesTo`（返回 `ReferenceIterator`，逐条数）。方向也进期望（spec 里每个锚点声明 `dir`），
runner 除了比 `refs` 还比 `dir`——否则 to 侧槽用错 getter 时读到 0，只要期望恰好是 0 就会被放过。

**索引兄弟 `#0`**：`<table>#<column>` 是 native reader 从 master record 的 `indexedColumn` 合成出来的
标签（`native/ghidra-native/src/db/native_reader.rs` 的 `label()`），Java 侧没有叫 `X#0` 的表——索引
后备表与主表同名（`db.MasterTable.createTableRecord` 用 primary 名 + `indexedColumn`），所以
`DBHandle.getTable(name + "#0")` 只能拿到 null。探针改走产品自己的路径：
`Table.getIndexedColumns()` + `Table.indexIterator(0)` 数条目，`IDX … columns=0 entries=N rows=N paired=1`，
并且**索引配对进 SHAPE fatal**（`indicesPaired`）。`dbdump --list` 那边仍按 `X#0` 标签出行数，两路对账。

## 判据（全部 fatal）

1. 两腿 `FROM REFS`/`TO REFS` 与每张动态主表、每张 `#0` 的 digest 逐字节同；两腿动态表名集合也必须相同。
2. native 腿 `nativeDecodes > 0`（内核进场代理指标）。
3. `rowWrites`/`rowDeletes` 逐操作**等于** manifest 期望，合计也等于期望；java 腿按“七格全 0”判。
4. 写后逐表 count 等于 manifest 声明值，两路对：负载 `getRecordCount`（索引槽为 `indexIterator` 条目数
   与 `mainRows` 相等）与 `dbdump --list rows`；缺表记 `ABSENT`，**不折 0**。
5. `writeRefused`/`deleteRefused` 等于期望；`REFUSE reason=` 行同时进 stage 日志与 `invariants.txt`
   （行数必须等于两者之和）。
6. 每腿 main/index 各跑一次 `dbdump --verify`，两次 exit 0。
7. `fallbackWarnings=0`（全局量，只读，不按域归因，不写死）。
8. 非退化分母：oracle 条目分列“M1 基线 / 构造新增”，写进 `report.md`。Gradle 套件不在本脚本内跑。

阶段 A 的 `SHAPE stage=A anchorMatches=… acctMatches=… shapeMatches=… indicesPaired=… mergeMatches=…`
把三层结论**分开**：

| 标志 | 只看 | 对应 CHECK |
|---|---|---|
| `anchorMatches` | 五个锚点的 `refs`/`dir`/`match` | `stage-a-anchors`（另有逐槽 `stage-a-anchor-<slot>`） |
| `acctMatches` | `from_delta/from_model` 与 `to_delta/to_model` | `stage-a-acct` |
| `shapeMatches` | 表形态（`BOUNDARY`）加 `indicesPaired` | `stage-a-shape` |

三层不共用一个布尔：一个锚点错只打红 `stage-a-anchors`，不会连带 `stage-a-acct`/`stage-a-shape`，失败
计数与失败层一一对应。`mergeMatches` 是第四条独立口径（`stage-a-merge`），不并入上面任何一条。
任一为 false 即 fatal。

## 契约坑（沿用 LS-6 / LS-7 M1）

- 日志前缀/后缀：先剥尾随空白，再剥 `INFO … .java> `，最后剥 ` (GhidraScript)`；锚定只在这之后做。
- `prior=null`、缺值保持 null，不折成空集；表缺失记 `ABSENT`。
- 脚本内不 `save()`；可写趟落盘由 headless 负责。
- oracle 头字段不含空格；`bytes`/`fnv` 取自 `dbdump --identity`，逐腿重建。
- 跨腿只比 `PAYLOAD` 等价的 digest 与形态计数；`COUNTERS`/`RESULT` 带腿归因，不参与比较。
- 不加 `key >= 0` 守卫；负键按表名（字符串）比对。

## 冒烟（无 JDK/Gradle/dbdump 时）

```bash
bash docs/programdb/tools/ls7-m2/smoke-ls7-m2-tools.sh /tmp/ls7-m2-smoke
```

桩件只回放契约形状（非真库证据），覆盖：happy=0、env-gap=3、digest-diff=1、count-mismatch=1、
counter-mismatch=1、verify-fail=1、fallback=1、missing-table=1、neg-baseline=1、from-delta=1、
idx-absent=1、to-anchor-from=1、acct-only=1、shape-only=1。前四条（neg-baseline / from-delta /
idx-absent / to-anchor-from）守住已修掉的四类期望错误：负键不认源库基线、阶段 A 增量把既有行当新建、
索引兄弟没参与形态判定、to 侧锚点用错方向。

`to-anchor-from`/`acct-only`/`shape-only` 同时是**分层独立性的证明**：各自只让对应的层 CHECK 变红，
另外两层必须 PASS。`run_case` 的第 4 个参数是 `;` 分隔的 CHECK 行清单，例如

```
CHECK stage-a-anchors FAIL;CHECK stage-a-acct PASS;CHECK stage-a-shape PASS
```

任一行没以预期判定出现，该分支就判 FAIL——避免“被别的检查兜住”也算过。

## CI 需要真跑的部分

本目录不产生“已跑过真库”的结论。需要 JDK 25 + Gradle + `cargo build --release --bin dbdump` +
原生库，才能产出真实 `store-manifest.json`、digest 与 verify 结果。接线单（
`feat/ls7-m2-reference-row-wiring`）未合入时，阶段 B 的 `rowWrites`/`rowDeletes` 必然为 0，
判据 3 会 FAIL——这是预期的门，不是工具缺陷。
