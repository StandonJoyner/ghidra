# LS-6 `M2` 写腿工具（产品零改动；范围 D1：两张 `symbolID` 主表）

本目录是 `LS-6` `M2` 的**写路径证据工具**，形态照 `docs/programdb/tools/ls6-m1/`。
**不改产品代码、不改 ABI、不改 `.gbf` 布局、不改任何开关默认**；产品接线由另一张 patch 承担
（`ls6-m2` 交付单：`FunctionNativeRowSwitch` 六计数 + 两个适配器接线 + `nativeRowWiringCounts()`）。

> **依赖顺序**：本目录的探针调用 `FunctionManagerDB.nativeRowWiringCounts()`，该方法随**产品 patch** 引入。
> 因此先合产品 patch，再合本目录；单独合本目录会编译失败。两个 patch 都以 `738d37ff` 为基线。

## 范围（`D1`）

只覆盖**有 `#0` 索引兄弟、M1 已量过 K1 与行数相等**的两张 `symbolID` 主表：

| 表 | 适配器（产品接线点） | 本目录覆盖 |
|---|---|---|
| `Function Data` | `FunctionAdapterV3` create/update/remove/iterate | 写 + 读 + 删 |
| `Thunk Functions` + `Thunk Functions#0` | `ThunkFunctionAdapterV0` 同上 + `iterate(long)` | 写 + 清（删）+ 索引 |

标签两表（`Function Tags` / `Function Tag Map`）**不在本工具范围**：其适配器按 `D1` 本单不接，
且标签 + 映射的构造负载已由 `ls6-m1/run-ls6-function-payload.sh` 背过；`M3` 出口再统一收。

## 文件

| 文件 | 作用 |
|---|---|
| `FunctionWritePayload.java` | 可写趟探针：在临时 scratch 块上造 8 个函数（`Flags` 八位组合）、签名来源、调用约定、返回值（void/struct）、thunk 建两条 + 清一条、建一个再删一个；事务提交后**同一 JVM** 采计数 |
| `run-ls6-function-writepair.sh` | 两腿编排：每腿独立工程副本 → 可写趟（探针 + 落盘）→ 只读 digest → `dbdump --verify` → 跨腿比对 → D3 判定 |
| `README.md` | 本文件 |

`TableDigest.java` / `TableRawDigest.java` 不复制到本目录，由 `TABLE_SCRIPTS` 指向
`Ghidra/Framework/DB/ghidra_scripts/`（`SCRIPTS` 只放本目录的探针）。

## 用法

```bash
TAG=npp SOURCE_PROJECT=/path/to/proj PROGRAM=notepad++.exe EVIDENCE=/path/to/evidence \
HEADLESS=/path/to/ghidra/support/analyzeHeadless DBDUMP=/path/to/dbdump \
DLL=/path/to/libghidra_native_db.so \
SCRIPTS=$PWD TABLE_SCRIPTS=/path/to/ghidra/Ghidra/Framework/DB/ghidra_scripts \
./run-ls6-function-writepair.sh
```

- `SOURCE_PROJECT` 下需已有 `ls6-m1.rep`（`PROJECT_NAME` 可覆盖）与一次 `-noanalysis` 导入。
- 每腿把 `SOURCE_PROJECT` **完整复制**到 `$WORK/<leg>/`（默认 `build/ls6-m2/$TAG`），再在副本上写；
  源工程与导入本身永不写入。
- 两腿差异面只有开关：java 腿 `nativeFunctionRowCodec=false`、native 腿 `true`；全局 C7 三开关两腿都开
  （没有它们连程序都构造不出来）。`nativeL2IndexRow` 与腿同值。

退出码：`0`=三条判据全中；`1`=FAIL（任何一条不中，**不降级成 warning**）；`3`=ENV-GAP（缺 JDK/Ghidra/`dbdump`/DLL/脚本）。

## D3 三条式判定（本工具的判据）

| # | 判据 | 工具落点 |
|---|---|---|
| ① | 两腿主表与 `#0` 的 digest 逐字节同 | `main-digests.txt`（`Function Data`、`Thunk Functions`）与 `index-digests.txt`（`Thunk Functions#0`）`cmp`；不等即 fatal |
| ② | native 腿 `rowWrites>0` 前提下 `writeRefused=0`、`deleteRefused=0`、`fallbackWarnings=0`；java 腿记 N/A | 可写趟提交后采 `FunctionManagerDB.nativeRowWiringCounts()` 与 `db.NativeIndexFieldIterator.fallbackWarnings()`；native 腿逐项断言，java 腿按 `DA230` §一.1 记 N/A，但**额外断言开关关时六计数全 0**（门控不动的接线自检） |
| ③ | 索引行数 == 主表行数，且四次 `dbdump --verify` exit 0 | `Thunk Functions` 与 `Thunk Functions#0` 的 `count=` 相等且 `>0`；每腿 2 次 `--verify`（主表 oracle + 索引 oracle），合计 4 次，逐次记退出码 |

`fallbackWarnings` 与 `unsupportedIterators` 是 `db` 包**全局量**：只读、不按域归因、不与 `writeRefused`/`deleteRefused` 折抵。
java 腿的 `fallbackWarnings=0` 是结构性空真值，**不作证据、不算失败**（`DA230` §一.1，本片设计 §3.5 订正注）。

## 产物（`$EVIDENCE/$TAG/`）

`java/`、`native/` 各一份：`write-manifest.txt`、`payload-only.txt`、`main-digests.txt`、`index-digests.txt`、
`main-oracle.txt` + `main-verify.{out,err}`、`index-oracle.txt` + `index-verify.{out,err}`、`verify.txt`（provenance +
计数 + 判定）、`*-payload.log` / `*-digest.log` / `*-index.log`。根目录：`main-digest-diff.txt`、
`index-digest-diff.txt`、`payload-diff.txt`、`report.md`。

每个 manifest 带 `RESULT: PASS`；`verify.txt` 带 `tag / leg / project / database / db-sha256 / db-bytes /
dll-sha256 / rows / switch / counters / globals / verdict / verify-exit` 头。

## 工具契约坑（`ls6-m1` 六条 + 本片新增一条）

1. **headless 前缀**：日志每行带 `INFO  <Script>.java> ` 前缀，`DIGEST` 必须**先剥前缀**再剥尾部空白、最后剥
   `(Script)` 后缀，顺序不能换；**不要**用行首锚定的 `^DIGEST ` 去 grep 日志。
2. **`null` 契约**：`getThunkFunctionIds` 允许返回 `null`；本工具不调用它。manifest 里 thunk 清除前的原值写成
   `prior=null`（不是空串、不是 `[]`），且清除后一律用 `getThunkedFunction(false) != null` 判定，不做真假合并。
3. **脚本内不 `save`**：headless 在脚本执行期间持事务/锁，脚本内 `save` 会报
   `Unable to lock due to active transaction`；落盘由 headless 在可写趟结束时完成（`DA230` §六 偏差 1）。
4. **oracle 头字段不带空格**：表名在头里写成 `Function_Data,Thunk_Functions`、`table=Thunk_Functions#0`。
5. **比较排除 `LEG` 与派生 FNV**：本工具不产 trace，因此天然没有 `LEG`/`TRACE-FNV`；manifest 跨腿比对只取
   `PAYLOAD` 行（`payload-only.txt`），`WIRING` 行按设计两腿不同（java 结构性 0）。
6. **缺表记 `ABSENT`**：主表或 `#0` 出现 `missing=1` 一律 fatal 并按 `ABSENT` 记账，**不折算成 `count=0`**；
   `count=0` 的空表也只验空表形状，不作行等价。
7. **（本片新增）负键表守卫不用 `>=0`**：函数行键 = `symbolID`，可能为负。本工具的守卫一律用存在性与相等性
   （`!= null`、`count` 相等、`removed=true`），**没有**任何 `key >= 0` 形式的判断。

## 与设计字面的差异（如实登记）

1. **不用 `DBHandle.saveAs`**：`saveAs` 产出独立 `.gbf`，`-process` 级两腿打不开独立文件；改为「每腿独立工程副本 +
   headless 在可写趟末落盘」（`DA230` §六 偏差 1），判据意图不变（两腿各自从**已落盘**数据读回）。
2. **`Calling Convention ID` 不是原值 0/2/255**：公开 API 只有按**名字**设调用约定（`Function.setCallingConvention`），
   原始行 id 由 `Calling Conventions`（`LS-5c`）分配，脚本无法钉 0/2/255。本工具在程序提供非默认调用约定时切换一次并记
   `name=...`，不提供则记 `callingConvention SKIP reason=no-alternative`，**不虚构 id 覆盖**。
3. **`Return Storage` 只经返回值类型驱动**：void 与 16 字节结构各一例，覆盖「该列随返回类型写入」这条路径；
   不直接写列值。
4. **undo/redo strict 未纳入**：设计 §3.6 要求 `M2` 用 strict 形态验行与索引句柄，但 `D3` 的三条式出口判据未列此项；
   本工具按 `D3` 落判据，undo/redo strict 作为 `M2` 残余登记，需另派（不在本工具内静默略过）。
5. **标签两表不在本工具**：见「范围」。
