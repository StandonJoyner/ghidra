# `LS-6` `M2` 写腿工具（`docs/programdb/tools/ls6-m2/`）交付报告

- 交付基线：`master` `738d37ff043a90a8badd562ea9f9fb74b3e31dda`
- 交付形态：**纯新增工具目录**（3 个新文件，0 改动、0 删除），产品代码零改动。
- 依赖：本目录探针调用 `FunctionManagerDB.nativeRowWiringCounts()`，该方法由**另一张产品 patch** 引入
  ⇒ **先合产品 patch，再合本 patch**；单独合本目录会编译失败（脚本本身不编译，探针会）。
- 本环境无 JDK/Gradle/Rust，**未编译、未跑 Ghidra、未跑语料**；静态校验 + 桩件动态冒烟（见 §6）。

---

## 1 交付物

| 文件 | 字节 | sha256 |
|---|---:|---|
| `ls6-m2-writepair-tools.patch` | **38,244** | `e0d62039cb25decde7a5d90b1fa4a73549288689b1abcc16d9940db7bab609be` |
| `REPORT.md`（本文件） | 见 `SHA256SUMS.txt` | 见 `SHA256SUMS.txt` |

目录：`/trae/shared/agv2_71d9804228987618ad97e6bef34805d1fdb15ef9/ls6-m2-tools/`

## 2 `git apply --check` 原文（在**精确** `738d37ff` 干净树上）

```
$ git -C /tmp/ls6m2tools-base rev-parse HEAD
738d37ff043a90a8badd562ea9f9fb74b3e31dda
$ git -C /tmp/ls6m2tools-base status --porcelain | wc -l
0
$ git -C /tmp/ls6m2tools-base apply --check -v ls6-m2-writepair-tools.patch
正在检查补丁 docs/programdb/tools/ls6-m2/FunctionWritePayload.java...
正在检查补丁 docs/programdb/tools/ls6-m2/README.md...
正在检查补丁 docs/programdb/tools/ls6-m2/run-ls6-function-writepair.sh...
$ echo $?
0
```

落地后再与工作树逐文件 `cmp`：**SAME ×3**，且可执行位保留（`run-ls6-function-writepair.sh` → `-rwxr-xr-x`，
补丁内 `new file mode 100755`）。临时 worktree 已移除，主仓未被切走。

## 3 改动文件与行数

| 文件 | 性质 | 增 | 删 |
|---|---|---:|---:|
| `docs/programdb/tools/ls6-m2/FunctionWritePayload.java` | 新增（292 行，模式 644） | 292 | 0 |
| `docs/programdb/tools/ls6-m2/run-ls6-function-writepair.sh` | 新增（359 行，模式 **100755**） | 359 | 0 |
| `docs/programdb/tools/ls6-m2/README.md` | 新增（99 行，模式 644） | 99 | 0 |
| **合计 3 文件** | | **750** | **0** |

未改产品 Java/Rust、未改 ABI（`GN_ABI_VERSION` 不动）、未改 `.gbf` 布局、未改任何开关默认；
`ls6-m1/` 目录一字未动（按 D4「不要混进 `ls6-m1/`」）。

## 4 工具做了什么（对应 D1–D5）

| 裁定 | 落点 |
|---|---|
| D1 只接两张 `symbolID` 主表 | 探针只写 `Function Data` + `Thunk Functions`（含 `#0`）；标签两表**不碰**，README「范围」写明理由 |
| D2 接线点与计数集 | 可写趟在**同一 JVM** 采 `FunctionManagerDB.nativeRowWiringCounts()`（六项）＋ `db.NativeIndexFieldIterator` 的 `fallbackWarnings`/`unsupportedIterators`；都写进 manifest 的 `WIRING` 行 |
| D3 出口三条式 | runner 逐条判定，任一不中 `fatal`（exit 1）：① 两腿 `main-digests.txt` / `index-digests.txt` `cmp` 逐字节同；② native 腿 `rowWrites>0` 且 `writeRefused=0`、`deleteRefused=0`、`fallbackWarnings=0`，java 腿记 N/A；③ `Thunk Functions` 与 `#0` 的 `count=` 相等且 `>0`，四次 `dbdump --verify` 全 0 |
| D4 写腿构造 | 每腿完整复制工程 → 可写趟 → headless 趟末落盘（**无 `DBHandle.saveAs`、脚本内不 `save`**）；脚本只在本目录 |
| D5 拒绝计数名 | runner 直接按 `writeRefused`/`deleteRefused` 断言，与 `fallbackWarnings` 并列、不合并、不折抵；README 声明「本片有 delete 面，不照抄 LS-8」 |

负载内容（全部落在临时 scratch 块 `LS6M2-SCRATCH` @ `0x70000000`，**不改语料行**）：

1. 8 个函数，覆盖 `Flags` 的 varargs / inline / noReturn 八种组合（bit0–2）；
2. 1 个 `SourceType.USER_DEFINED`（签名来源位 4–6）；
3. 程序提供非默认调用约定时切换一次（否则 `SKIP reason=no-alternative`，不虚构 id）；
4. 返回值 void 与 16 字节结构各一（`Return Storage` 列随返回类型写入）；
5. thunk 建 A→B、建 C→D、清 C→D（**插入与删除两个方向**，留下 1 条 thunk 行做正向索引例）；
6. 建 1 个函数再删（行级删除路径）。

## 5 工具契约坑落实（六条 + 本片新增）

| 坑 | 落实 |
|---|---|
| headless 前后缀剥离顺序 | `digest_lines()`：先 `sed 's/.*(DIGEST )/\1/'` 剥前缀 → 去尾空白 → 再去 `(Script)` 后缀；**无**行首锚定 grep。桩件冒烟里日志故意带 `INFO  TableDigest.java> …(TableDigest)`，解析正确 |
| `null` 契约 | thunk 清除前的原值写 `prior=null`；判定一律 `getThunkedFunction(false) != null`，不把 `null` 与空集合并 |
| 脚本内不 `save` | 探针无任何 `save`/`saveAs` 调用（grep 命中项全为注释声明）；落盘由 headless 趟末完成 |
| oracle 字段不带空格 | 头里写 `tables=Function_Data,Thunk_Functions`、`table=Thunk_Functions#0` |
| 比较排除 `LEG` 与派生 FNV | 本工具不产 trace；manifest 跨腿只比 `PAYLOAD` 行（`WIRING` 行两腿本应不同） |
| 缺表记 `ABSENT` | 主表或 `#0` 出现 `missing=1` → 立即 fatal 并记 ABSENT，**不折算 `count=0`** |
| **新增：负键守卫不用 `>=0`** | 守卫只用存在性/相等性（`!= null`、`removeFunction` 返回 true、`count` 相等、`getFunctionAt` 复查）；源码中 `>= 0` 仅出现在注释里 |

## 6 静态校验结果

| 校验 | 方法 | 结果 |
|---|---|---|
| `bash -n` | `bash -n run-ls6-function-writepair.sh` | **OK**（无语法错误） |
| 内嵌 Python | `grep python3\|PY<<` | **无内嵌 Python**，`py_compile` 不适用 |
| Java 括号/字符串平衡 | 状态机扫描（跳过注释/字符串/字符字面量） | **OK**，无未闭合、无错配 |
| Java API 对照仓库源码 | `Function.getThunkedFunction(boolean)`（`Function.java:675`）、`setThunkedFunction`（`:707`，允许 `null` 清除）、`setVarArgs`（`:582`）、`setInline`（`:594`）、`setNoReturn`（`:606`）、`setSignatureSource`（`:265`）、`setCallingConvention`（`:660`）、`setReturnType`（`:188`）、`FunctionManager.getCallingConventionNames()`（`FunctionManager.java:56`）、`getDefaultCallingConvention()`（`:63`）、`removeFunction(Address)`、`Memory.createUninitializedBlock(String,Address,long,boolean)`（`Memory.java:281`）、`Memory.getBlock(String)`（`:441`）、`Struct/ureDataType(String,int)`（`StructureDataType.java:49`）、`VoidDataType.dataType`（`:28`）、`db.NativeIndexFieldIterator.fallbackWarnings()`（`:157`）/`unsupportedIterators()`（`:153`）、`FunctionManagerDB.nativeRowWiringCounts()`（产品 patch 引入） | **全部一致** |
| 桩件动态冒烟 | 用 `/tmp` 下的 `analyzeHeadless` / `dbdump` 桩件跑真脚本（不触 Ghidra/JDK）：正常路径 + 四条判据失败路径 + env-gap | 见下表，**判定与退出码均符合设计** |

桩件冒烟（脚本逻辑，不是产品证据）：

| 场景 | 期望 | 实测 |
|---|---|---|
| happy path | exit 0，`RESULT: PASS`，两腿 digest MATCH、native 计数 PASS、`2/2` 腿四次 verify 全 0 | **exit 0** |
| native `rowWrites=0` | exit 1 + 「rowWrites=0, expected > 0 (D3-2 precondition)」 | **exit 1**，原文一致 |
| native `fallbackWarnings=1` | exit 1 + 「fallbackWarnings=1, expected 0 on the native leg (D3-2)」 | **exit 1**，原文一致 |
| `#0` count 与主表不等 | exit 1 + 「Thunk Functions#0 count=2 != main count=1」 | **exit 1**，原文一致 |
| `dbdump --verify` 非 0 | exit 1 + 「main verify failed exit=1」 | **exit 1**，原文一致 |
| 缺 headless | exit 3 且列缺失项 | **exit 3** |

另：未跑 `shellcheck`（环境无）；`bash -n` 之外的行级校验靠上述桩件路径覆盖。

## 7 与设计字面的差异 / 残余（如实登记）

1. **`Calling Convention ID` 不是原值 0/2/255**：公开 API 只能按名字设调用约定，原始行 id 由 `Calling Conventions`（`LS-5c`）分配；工具在存在非默认约定时切一次并记名字，否则记 `SKIP`，**不虚构 id 覆盖**。
2. **`Return Storage` 只经返回类型驱动**（void / 16 字节结构各一），不直接写列值。
3. **undo/redo strict 未纳入**：设计 §3.6 要求 `M2` 验 strict 形态，但 `D3` 三条式未列；本工具按 `D3` 落判据，undo/redo 作为 `M2` 残余**显式登记**，不静默略过。
4. **标签两表不在本工具**（`D1` 未接其适配器；标签构造负载已由 `ls6-m1/run-ls6-function-payload.sh` 承担）。
5. **`TABLE_SCRIPTS` 是新变量**：`TableDigest.java` / `TableRawDigest.java` 在 `Ghidra/Framework/DB/ghidra_scripts/`，不复制进本目录；不设此变量时回落到 `SCRIPTS`（与 `ls6-m1` 行为兼容），但那样 preflight 会判 env-gap。

## 8 环境披露

- 工作区仓库 HEAD 为 `e9bf5456 feat: update workspace`（环境自动提交，内容为上一轮报告目录），非本单所为；本单只新增 `docs/programdb/tools/ls6-m2/` 三个文件，未 commit、未 push。
- 上一轮产品 patch 的代码改动仍在工作树未提交状态；本单 patch **只含** `docs/programdb/tools/ls6-m2/`（用 pathspec 隔离生成），不含产品改动、不含报告目录。
- `git apply --check` 在精确 `738d37ff` 的独立 worktree 上验证，验证后已移除。
