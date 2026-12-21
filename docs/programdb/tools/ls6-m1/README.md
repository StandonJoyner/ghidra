# LS-6 `M1-A` 工具层（产品零接线）

本目录是 `LS-6`（Function 域）`M1` 的**只读取证工具**，按 `LS-8` `M1` 已验证的形态落
（`docs/programdb/tools/ls8-m1b/`）。**不改产品代码、不改 ABI、不改 `.gbf` 布局、不改任何开关默认**；
本目录只出工具，不出证据、不关账。

## 文件

| 文件 | 作用 |
|---|---|
| `FunctionReadTrace.java` | Ghidra headless 只读探针：按片设计 §3.3 的六个读入口输出返回序列 |
| `run-ls6-function-pair.sh` | 两腿（Java / native）编排：trace → 索引 oracle → 主表 digest → `dbdump --verify` → trace/oracle 比对 |
| `FunctionPayload.java` | ⑤ 构造负载：经公开 API 造两条带标记的标签 + 映射 + 一条 thunk 关系（`Function.setThunkedFunction`），并落 manifest |
| `run-ls6-function-payload.sh` | ⑤ 两腿编排：每腿独立工程副本 → 可写负载 → 只读 digest/trace → `dbdump --verify` → 跨腿比对 |
| `FunctionInvariantProbe.java` | 附加不变量：`fallbackWarnings`（全局计数）+ K1 原始键判定，只读 |
| `run-ls6-function-invariants.sh` | 附加不变量两腿两相（负载前 / 负载后）编排：计数 + 四张主表 digest + 两个索引兄弟，汇成一张表 |

## 用法

```bash
TAG=npp SOURCE_PROJECT=/path/to/proj PROGRAM=notepad++.exe EVIDENCE=/path/to/evidence \
HEADLESS=/path/to/ghidra/support/analyzeHeadless DBDUMP=/path/to/dbdump \
DLL=/path/to/libghidra_native_db.so SCRIPTS=$PWD \
./run-ls6-function-pair.sh
```

`SOURCE_PROJECT` 下需已有 `ls6-m1.rep`（`PROJECT_NAME` 可覆盖）与一次 `-noanalysis` 导入；
脚本以 `-process -readOnly` 复开同一库跑两腿，不重新导入、不改库。

退出码：`0`=PASS；`1`=FAIL（trace/oracle 不等价、行数或计数漂移、`dbdump --verify` 非 0）；
`3`=ENV-GAP（缺 JDK/Ghidra/`dbdump`/DLL/脚本，未跑）。

产物（`$EVIDENCE/$TAG/`）：`java/read-trace.txt`、`native/read-trace.txt`、
`java|native/rawkey-oracle.txt`、`java|native/main-oracle.txt`、`java|native/verify.txt`、
`read-trace-diff.txt`、`trace-fnv.txt`、`oracle-diff.txt`、`report.md`。

## trace 形态（沿用 `LS-8`）

- 首行 `LEG requested ...` 是唯一允许两腿不同的数据行，**不参与** body FNV。
- 每个 section 逐行带腿内序号与行键；section 尾 `*-END count=... fnv=...`。
- 末行 `TRACE-FNV` 是派生自检行：比较时**排除**，由 `trace-fnv.txt` 的 Python 逐行重算覆盖
  （`no_derived` / `data_only` 两值，`data_only` 必须两腿相同）。
- 数据行逐字节比较（顺序敏感）；`null`、空串、空集分别记为 `null` / `""` / `empty`。
- `THUNKS` 的 `ids=` 三态分明：契约返回 `null` 记 `ids=null`，非 `null` 空列表记 `ids=[]`，
  有值记 `ids=[<hex>,<hex>,...]`（升序、逗号分隔）。`null` 与空列表不合并写法，两腿须逐字节相同。

## 六个读入口（片设计 §3.3）

| §3.3 行 | 入口 | 本探针位置 |
|---|---|---|
| 1 | `FunctionManagerDB.getFunction(long)` / `getFunctionAt` | `POINT key=... row=... at=...` |
| 2 | 全表遍历 | `FULL`（`FunctionManager.getFunctions(true)`） |
| 3 | `getFunctionCount()` | `COUNT n=... iterated=...`（runner 断言两者相等） |
| 4 | thunk 按被引用函数查 | `THUNKS key=... n=... ids=null\|[]\|[hex,...]`（`FunctionManagerDB.getThunkFunctionIds`，契约允许返回 `null`） |
| 5 | 标签映射按函数查 | `TAGS key=... n=... tags=...`（`Function.getTags()`） |
| 6 | 标签全表 | `TAG-TABLE ...`（`FunctionTagManager.getAllFunctionTags()`） |

## 与 §3.3「走向」列的差异（如实登记）

1. §3.3 第 2 行写的是 `adapter.iterateFunctionRecords()`，该 adapter 方法在现行产品里**没有调用点**
   （`FunctionAdapterV3` 只在旧版升级路径外暴露，公开遍历走 `FunctionManager.getFunctions(true)`）。
   trace 覆盖的是**公开全表遍历入口**；`table.iterator()` 这一存储缝由 `TableDigest.java` 主表 digest 覆盖。
2. 第 4/5/6 行的 `table.indexIterator(...)` 在包私有的 adapter 内；GhidraScript 与产品类加载器不同运行时包，
   取不到包私有成员，故经**公开 API** 触发同一读路径（`getThunkFunctionIds` / `getTags` / `getAllFunctionTags`），
   索引存储键另由 `TableRawDigest.java -StoredKeys` + `dbdump --verify` 逐键覆盖。
3. 若需逐字覆盖 `iterateFunctionRecords()` 本身，须产品侧开包可见性或另立测试，**不在 `M1-A` 放行范围**，
   按片设计 §5.2 停车另裁。

## 不覆盖（`run-ls6-function-pair.sh` 的边界）

- **标签两表构造负载**：两语料 `Function Tags` / `Function Tag Map` 均 absent，absent 只证「不存在」；
  行等价由**另一条腿**背 —— `run-ls6-function-payload.sh`（见下节）。只读 pair 脚本本身不建表、不写库。
- `Thunk Functions` 0 行按 **EMPTY** 记（只证空表形状），**不作行等价**；oracle 里 `count=0`/`missing=1`
  条目被剔除并在 `verify.txt` 记 `main_empty` / `index_empty`。

## ⑤ 构造负载（`run-ls6-function-payload.sh`）

```bash
TAG=npp SOURCE_PROJECT=/path/to/proj PROGRAM=notepad++.exe EVIDENCE=/path/to/evidence \
HEADLESS=... DBDUMP=... DLL=... SCRIPTS=$PWD \
./run-ls6-function-payload.sh
```

每腿独立复制 `SOURCE_PROJECT`（导入本身永不写入），然后：

1. **可写趟**：`FunctionPayload.java` 在事务里建两条标签、写映射、并把第二个非外部函数设为第一个的 thunk
   （`Function.setThunkedFunction` → `ThunkFunctions` 行 + `Thunk Functions#0` 索引行）；本趟结束时由 headless
   落盘（脚本内不显式 `save`：headless 在脚本执行期间持事务/锁，显式 `save` 会报
   `Unable to lock due to active transaction`，而它在趟末本来就会保存）；
2. **只读趟**：`FunctionReadTrace.java` 六入口（须仍 `RESULT: PASS`）、`TableDigest.java` 两张标签表、
   `TableRawDigest.java storedkeys` 的 `Function Tag Map#0` 与 `Thunk Functions#0`；
3. `dbdump --verify` 逐 oracle 跑，退出码逐个记录。

构造数据的标记写在数据自身里，便于一眼辨认、且不会混进语料统计：

- 标签名 `LS6M1-CONSTRUCTED-TAG-A` / `-B`，注释 `constructed payload for LS-6 M1 evidence (LS6M1-CONSTRUCTED); not corpus data`；
- manifest（`<program>.payload-manifest.txt`）列出标签名/id、每条映射的函数入口偏移与标签名、thunk 的
  `func` 与 `target` 偏移；两腿 manifest 必须逐字节相同。

判据（任一不中即 exit 1）：`Function Tags` count=2、`Function Tag Map` 与 `Function Tag Map#0` count>0 且相等、
`Thunk Functions#0` count=1；两腿全部 DIGEST 与 manifest 逐字节相同；三份 `dbdump --verify` 退出码全 0；
六入口两腿仍 `RESULT: PASS` 且 trace 除 `LEG`/`TRACE-FNV` 外逐字节相同。

**与片设计字面的差异（如实登记）**：设计写的是 `DBHandle.saveAs` 落盘。`saveAs` 出来的是**独立 `.gbf`**，
`-process` 级的两条读腿只能读工程库、打不开独立文件，所以这里改为「每腿独立工程副本 + 由 headless 在可写趟末
落盘」，落盘后的 `db-sha256` 逐腿记录在 `verify.txt`。判据意图不变：两腿各自从**已落盘**的数据读回并比对。

## 附加不变量（`run-ls6-function-invariants.sh`）

片设计 §4.2 末段：「`fallbackWarnings=0`；`Thunk Functions#0` 与 `Function Tag Map#0` 的索引行数 == 主表行数；
`Function Data` / `Thunk Functions` 的键**不出现**由内核新分配的记录号（K1，§1.2）。」

```bash
TAG=npp SOURCE_PROJECT=/path/to/proj PROGRAM=notepad++.exe EVIDENCE=/path/to/evidence \
HEADLESS=... DBDUMP=... DLL=... SCRIPTS=$PWD \
./run-ls6-function-invariants.sh
```

两腿（Java / native）× 两相（`before` = 导入原样；`after` = 独立副本 + 构造负载），每格取：

- `fallbackWarnings`：`FunctionInvariantProbe` 打印 `NativeIndexFieldIterator.fallbackWarnings()`。
  这是**全局**的 DB 索引迭代计数，**不按域归属**（与 `LS-8` `M2` 同口径），所以 `M1` 只报读数、不宣称它是本域的写路径证据。
- 行数：`TableDigest.java` 取四张主表（`Function Data` / `Thunk Functions` / `Function Tags` / `Function Tag Map`），
  `TableRawDigest.java storedkeys` 取两个索引兄弟（`Thunk Functions#0` / `Function Tag Map#0`），逐一比对。
  `absent` 与 `0` 分开写：表不存在记 `ABSENT`，不折算成 0。
- K1：`FunctionInvariantProbe` 直接读两表的**原始记录键**，每个键必须①找到同名键的函数、②在该 id 上存在符号、
  ③该符号就是该函数自己的符号（键 == `function.getSymbol().getID()`）；三类不命中之和记 `hits`。
  内核新分配的记录号会落在①/②上。

任一不变量不中，`report.md` 写实际值与 `violations` 列表并以 exit 1 结束——不调负载、不改判据去凑。
