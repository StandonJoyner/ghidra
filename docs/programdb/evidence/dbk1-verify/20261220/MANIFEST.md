# DBK-1 复核证据清单（2026-12-20）

`db.DBIndexedTableTest` 24 例与 `0x35` 归因探针的复核留档。
结论落账：`decision-log-da153-slices.md` **DA223**；报告见同目录 `REPORT.md`。

## 1. 运行

| 项 | 值 |
|---|---|
| run | <https://github.com/StandonJoyner/ghidra/actions/runs/50610549577> |
| 结论 | **success** |
| head | `aec566a8` |
| 时长 | 约 **5 min** |
| artifact | **`dbk1-verify`**，**13,654 B** |
| 复核基线（workflow `ref`） | `d9fa33dc8e28c991a66fe6742ee549070385d804` |
| 工具 | `docs/programdb/tools/dbk1-verify/` |

## 2. 结果

- `db.DBIndexedTableTest`：**tests=24 failures=0 errors=0 skipped=0**（24 例逐例 PASS，名单见 `24-cases.tsv`）。
- 探针原文：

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

- 定性：正控证明原生 DLL 生效（不是全 Java 空绿）；`0x35` 仍不可路由、`KeyOrder` 无 `0x35`、
  `compare_var_keys` 仍字符串序 ⇒ **24/24 绿成立，但为「回退下的绿」，原生 Binary 索引读能力仍缺**。

## 3. 随目录入库的文件

| 文件 | 字节 | 行数 | sha256 |
|---|---:|---:|---|
| `REPORT.md` | 见下 | 78 | `456e7d65fa44affc8211d0a7491c06be0bd77981ad612c2be9bcba4779f3d399` |
| `24-cases.tsv` | 4,216 | 25 | `469162811d2abd530c1ea2ae581d363bd8f4dc24d777fb89ab199f9c80ef2be9`（源文件原样） |
| `MANIFEST.md` | 本文件 | — | — |

> `24-cases.tsv` 的 `local_run_2026-12-20` 列是**跑前**状态（`NOT_RUN(no JDK/Gradle)`）；本轮实跑结果以 §2 为准。
> `REPORT.md` 的字节数由交付报告给出（本文件不内嵌自身与报告的体积，避免写入后自我失效）。

## 4. 留在 artifact 内、未入库的文件

artifact `dbk1-verify`（13,654 B）内含下列日志/XML/指纹，属可再生产物，不重复入库：

1. `build/dbk1/*.log`（含 `Dbk1BreakdownProbeTest.log` 与 24 例测试日志）
2. `build/native.sha256`（内核 `.so` 指纹）
3. `TEST-db.DBIndexedTableTest.xml`（24 例 JUnit XML）
4. `TEST-db.Dbk1BreakdownProbeTest.xml`（探针 XML）
5. `ghidra_native_build.properties`（`build/resources/main` 下的原生构建属性）

## 5. 边界

1. 只证 npp 无关的两问：24/24 是否绿、绿是否来自原生。**不证** `0x35` 有原生读能力。
2. `0x35` 的键序与二进制比较仍缺，DBK-1 终态未满足；不得据本清单宣称 DBK-1 已修复。
3. 换基线必须按 `docs/programdb/tools/dbk1-verify/README.md` 重跑，本清单独立于 `d9fa33dc`。
