# DBK-1 复核报告：`DBIndexedTableTest` 24/24 绿，但为「回退下的绿」

- 基线：`d9fa33dc8e28c991a66fe6742ee549070385d804`（workflow 内 `actions/checkout` 固定 `ref`）
- 日期：2026-12-20
- 结论落账：`decision-log-da153-slices.md` **DA223**
- 工具：`docs/programdb/tools/dbk1-verify/`（`ci-dbk1-verify.yml` + `Dbk1BreakdownProbeTest.java`）

## 1. 运行

| 项 | 值 |
|---|---|
| run | <https://github.com/StandonJoyner/ghidra/actions/runs/50610549577> |
| 结论 | **success** |
| head | `aec566a8` |
| 时长 | 约 **5 min** |
| artifact | `dbk1-verify`，**13,654 B** |

## 2. 结果一：24/24 绿

`db.DBIndexedTableTest`：**tests=24 failures=0 errors=0 skipped=0**，24 条逐例 PASS。
逐例名单、所在行号与重建依据见同目录 `24-cases.tsv`。

> **`24-cases.tsv` 的 `local_run_2026-12-20` 列写的是跑前状态（`NOT_RUN(no JDK/Gradle)`）**，该文件按源文件
> sha256 `469162811d2abd530c1ea2ae581d363bd8f4dc24d777fb89ab199f9c80ef2be9` 原样入库；本轮实跑结论以
> §1 的 run 与本节 24/24 为准，不以后一列的旧状态为准。

## 3. 结果二：绿不是原生 `0x35` 能力，是回退

探针原文（artifact 内 `Dbk1BreakdownProbeTest.log`）：

```
DBK1_IS_ROUTABLE_0x35=false
DBK1_POSITIVE_CONTROL_POINT_QUERIES_DELTA=1
DBK1_UNSUPPORTED_DELTA=1
DBK1_SERVED_ROWS_DELTA=0
DBK1_POINT_QUERIES_DELTA=0
DBK1_FALLBACK_WARNINGS_DELTA=0
REASON key_order_unmapped count=1
COLUMN dbk1bin#0 reason=key_order_unmapped count=1
```

- **正控成立**：`DBK1_POSITIVE_CONTROL_POINT_QUERIES_DELTA=1`——同一 JVM 内可路由的 `0x33` 点查确由内核作答，
  说明原生 DLL 已加载生效。若 DLL 缺失、全部走 Java，这个值会是 `0`，24/24 绿就没有意义。
- **`0x35` 仍不可路由**：`IS_ROUTABLE_0x35=false`；拒绝发生在 `FieldIndexTable.refusesUnmappedKeyOrder()`
  （原因 `key_order_unmapped`），在**碰内核之前**返回，由 Java B-tree 作答。
- `UNSUPPORTED_DELTA=1` 而 `FALLBACK_WARNINGS_DELTA=0`：属「门控拒绝」而非运行期告警回退。
- `SERVED_ROWS_DELTA=0`、`POINT_QUERIES_DELTA=0`：内核没有服务任何 `0x35` 行或点查。

代码侧对应（只读核对）：

1. `KeyOrder::for_key_type` 没有 `0x35` 条目，落到 `unsigned()`；
2. `compare_var_keys` 对值部分仍用字符串序（UTF-16），不是 `BinaryField` 的逐字节序；
3. `NativeIndexFieldIterator.isRoutableKeyType(0x35)` 为 `false`。

## 4. 定性

- DBK-1 的**解除条件**（DA201：「`DBIndexedTableTest` 24/24 绿」）**按字面已满足**。
- DBK-1 的**终态**（DA201：「`key_shape` 返回 `Var{pk_len:Some(8)}` 且 Var-key family 支持二进制键」）
  **未满足**：`0x35` 的原生键序与二进制比较都缺。
- 因此本次只回答「是否 24/24 绿、绿是不是原生」两问：**24/24 绿成立，但原生 Binary 索引读能力仍缺**；
  **不宣称 DBK-1 已修复**，也不把 24/24 绿当作 `0x35` 原生能力的证据。

## 5. 证据清单

| 文件 | 说明 |
|---|---|
| `REPORT.md` | 本文件 |
| `24-cases.tsv` | 24 例逐例名单与依据（源文件原样，见 §2 的表头说明） |
| `MANIFEST.md` | run 链接、artifact 名与大小、探针原文、artifact 内未入库的日志/XML 清单 |

日志与 JUnit XML（`build/dbk1/*.log`、`TEST-db.DBIndexedTableTest.xml`、`TEST-db.Dbk1BreakdownProbeTest.xml`、
`native.sha256`、`ghidra_native_build.properties`）留在 artifact `dbk1-verify` 内，未入库。

## 6. 边界

1. docs-only：不改产品代码、不改测试、不改开关默认、不改 ABI、不改 `.gbf` 布局。
2. 本报告只覆盖 `0x35` 这一键型；不推及其它 Var-key 家族或其它索引族。
3. 复核用 workflow 的基线固定为 `d9fa33dc`；换基线须重跑，不得沿用本报告数字。
