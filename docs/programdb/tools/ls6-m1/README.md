# LS-6 `M1-A` 工具层（产品零接线）

本目录是 `LS-6`（Function 域）`M1` 的**只读取证工具**，按 `LS-8` `M1` 已验证的形态落
（`docs/programdb/tools/ls8-m1b/`）。**不改产品代码、不改 ABI、不改 `.gbf` 布局、不改任何开关默认**；
本目录只出工具，不出证据、不关账。

## 文件

| 文件 | 作用 |
|---|---|
| `FunctionReadTrace.java` | Ghidra headless 只读探针：按片设计 §3.3 的六个读入口输出返回序列 |
| `run-ls6-function-pair.sh` | 两腿（Java / native）编排：trace → 索引 oracle → 主表 digest → `dbdump --verify` → trace/oracle 比对 |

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

## 不覆盖（本工具的边界）

- **标签两表构造负载**：两语料 `Function Tags` / `Function Tag Map` 均 absent，absent 只证「不存在」；
  行等价必须由构造负载背（`DBHandle.saveAs` → 双腿 digest → `dbdump --verify`），属 `M1` 另一条腿，
  本工具不建表、不写库。
- `Thunk Functions` 0 行按 **EMPTY** 记（只证空表形状），**不作行等价**；oracle 里 `count=0`/`missing=1`
  条目被剔除并在 `verify.txt` 记 `main_empty` / `index_empty`。
- 本沙箱未跑语料：只做 `bash -n` 与 Python 片段 `py_compile` 静态校验，未跑 Java 编译/Gradle/Ghidra。
