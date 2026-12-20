# DBK-1 复核工具（`DBIndexedTableTest` 24 例 + `0x35` 归因探针）

回答两个问题，且只用 JUnit XML 与内核计数器作答：

1. `db.DBIndexedTableTest` 的 24 例在**原生索引行闸门打开**时是否全绿？
2. `IndexField(Binary, Long)`（键型 `0x35`）是被内核原生服务，还是被拒回 Java？

复核结论见 `docs/programdb/evidence/dbk1-verify/20261220/`（`REPORT.md` / `MANIFEST.md`）与
`decision-log-da153-slices.md` **DA223**：**24/24 绿成立，但为「回退下的绿」，原生 `0x35` 能力仍缺**。

## 1. 文件

| 文件 | 作用 |
|---|---|
| `ci-dbk1-verify.yml` | 复核 workflow：检出固定基线 → 构内核 → `:DB:test --tests db.DBIndexedTableTest` → 跑探针 → 断言探针值 → 上传证据 |
| `Dbk1BreakdownProbeTest.java` | 探针：正控（可路由 `0x33` 点查必须由内核作答）+ `0x35` 归因（`REASON` / `COLUMN` breakdown） |
| `README.md` | 本文件 |

两个文件的 sha256 见 §6；workflow 触发**只有 `workflow_dispatch`**。

## 2. 前置（GitHub 侧）

1. **workflow 必须先存在于默认分支**，才能在 Actions 页看到并 `workflow_dispatch`——
   GitHub 只从默认分支枚举可手动触发的工作流。因此本文件须先合入默认分支，再在 Actions 上手动 Run。
2. workflow 内 `actions/checkout` 的 `ref` 固定为 `d9fa33dc8e28c991a66fe6742ee549070385d804`；
   换基线要同时改这一行，否则复核的不是目标提交。
3. 运行环境由 workflow 自备（JDK 25、Rust stable、`cargo build --release`），本机复跑需要同样的
   JDK 25 + Gradle 9 + 原生链接器，**不需要**外部语料或数据库。

## 3. scratch 复跑（只在临时分支）

默认分支上的版本没有 push 触发，只能手动 dispatch。若要在**临时分支**上改一行就自动跑（scratch），
必须临时加一个 push 触发：

```yaml
on:
  workflow_dispatch:
  push:
    branches: [ <scratch-branch> ]
```

规则：

- 该 push 触发**不得进 master**；scratch 分支用完即删，合并前必须回退成只有 `workflow_dispatch`。
- 临时 workflow 文件名不要与既有 required check 重名，避免影响分支保护。
- 本目录归档的文件是**无 push 触发**版本，即可合入 master 的形态。

## 4. 期望值（断言原样，任一不满足即 FAIL）

| 探针/断言 | 期望 | 含义 |
|---|---|---|
| `DBK1_IS_ROUTABLE_0x35=` | `false` | `0x35` 不在 `NativeIndexFieldIterator.isRoutableKeyType` 的可路由集合内 |
| `DBK1_POSITIVE_CONTROL_POINT_QUERIES_DELTA=` | `> 0`（实测 `1`） | **正控**：同一 JVM 内可路由的 `0x33` 点查确由内核作答 ⇒ 不是「DLL 缺失导致全 Java 空绿」 |
| `DBK1_UNSUPPORTED_DELTA=` | `1` | `0x35` 请求在 `FieldIndexTable` 被记为不支持 |
| `DBK1_SERVED_ROWS_DELTA=` | `0` | 内核未服务 `0x35` 行 |
| `DBK1_POINT_QUERIES_DELTA=` | `0` | `0x35` 无原生点查 |
| `DBK1_FALLBACK_WARNINGS_DELTA=` | `0` | 走的是「拒绝→Java 作答」，不是运行期告警回退 |
| `REASON key_order_unmapped count=` | `1` | 拒绝原因＝键序未映射（`KeyOrder` 无 `0x35`） |
| `COLUMN dbk1bin#0 reason=key_order_unmapped count=` | `1` | 归因落到具体列 |

`DBIndexedTableTest` 侧期望 `tests=24 failures=0 errors=0 skipped=0`，24 例逐例 PASS（名单见
`docs/programdb/evidence/dbk1-verify/20261220/24-cases.tsv`）。

⚠️ 正控只证明「原生读路径生效」，**不证明** `0x35` 有原生能力：`0x35` 的绿来自 Java B-tree 作答。

## 5. 产物

- artifact 名：**`dbk1-verify`**（含 `build/dbk1/*.log`、`native.sha256`、两份 `TEST-*.xml`、
  `ghidra_native_build.properties`）。
- 入库只保留可读的小文本（`REPORT.md`、`24-cases.tsv`、`MANIFEST.md`）；日志与 XML 留在 artifact 内，不重复入库。

## 6. 归档文件 sha256

| 文件 | sha256 |
|---|---|
| `ci-dbk1-verify.yml` | `109b1da51348fa357dd4c8e8be967b6a4329ec8f1e30956dd956bc4d67b2fee6` |
| `Dbk1BreakdownProbeTest.java` | `9890c3a05a29dc9632ff65846ef0f7d7ac94afcd8e527f2ae117e6623e69804f` |

> 归档前已核对：workflow 只有 `workflow_dispatch`（`grep -c 'push:' = 0`），未带 scratch 的 push 触发；
> 若上游源文件带 push 触发，入库时必须删掉该分支再落盘。
