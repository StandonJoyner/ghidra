# LS-8 M1 工具补丁 v3：缺表计 `absent`，不再误判 FAIL

- 基线：master `a58a482c0fb38c19123e14aba781775101a190e8`
- 分支：`ls8-keyfnv-toolfix`（本地）；v3 提交 `0488cd0b`
- 范围：只改两个脚本，未改产品代码；未 push、未合并
- 数据层结论沿用 v2：旧口径 26 PASS / 6 FAIL，新口径 32/32 PASS，
  6 张 `0x34` 全转 PASS，`0x33` 两表仍 MATCH

## 1. 问题

v2 把「本次导入不存在的表」当成错误：

```
RESULT: FAIL tables=22 digests=33 expected=33 errors=1
RESULT: FAIL reason=BigRefList_20000000003fcfa0: missing table
```

`BigRefList_<addr>` 是按地址派生的表，调用方的表清单是超集，本次导入没有创建它。
33 个 digest 全部产出，实际读取没有任何失败。

## 2. v3 改动（仅 `TableRawDigest.java` + `verify-rawkey-read.ps1` 注释）

### 2.1 缺表单独计数

- `table == null`：打印 `ABSENT <name>`（**不再**打印 `DIGEST <name> missing=1`，
  避免被 wrapper 的 `DIGEST ` 过滤当成一条 digest），`absent++`，不参与 FAIL 判定。
- 计数分离：
  - `absent`：表在本次导入中不存在/未创建；
  - `errors`：逐列 try/catch 捕获的真实读取/反射/写出异常，以及「表存在但没有索引列」
    （请求本身无法产出索引 digest）。
- `expected` 只累计**存在且带索引**的表的索引列数。

### 2.2 PASS 条件与输出

```java
errors.isEmpty() && digests == expected && expected > 0
```

- PASS：`RESULT: PASS tables=<n> digests=<n> absent=<n>`
- FAIL：`RESULT: FAIL tables=<n> digests=<n> expected=<n> absent=<n> errors=<n>`
  逐条 `RESULT: FAIL reason=<table>#<col>: <exception>`
- 无表名参数：`RESULT: FAIL tables=0 digests=0 expected=0 absent=0 errors=1` +
  `reason=no-tables`

对本次 M1：

```
RESULT: PASS tables=22 digests=33 absent=1
```

### 2.3 保留语义

- 逐列 `try/catch` 保留：一个坏列不掩盖其余列。
- 每个存在的表的每个索引列都必须产出 digest；`digests != expected` 仍 FAIL。
- 默认（不传 `storedkeys`）不打印 `RESULT`，旧口径与旧调用行为不变。
- wrapper 的 `-StoredKeys` 仍以 `RESULT: PASS` 为门禁；`ABSENT` 行不进入 oracle。

## 3. 改动文件

| 文件 | 改动 |
|---|---|
| `Ghidra/Framework/DB/ghidra_scripts/TableRawDigest.java` | 缺表 → `ABSENT`/`absent`；`errors` 只收真实错误；PASS/FAIL 文案加 `absent=` |
| `docs/programdb/tools/verify-rawkey-read.ps1` | 仅更新 `-StoredKeys` 门禁的注释与错误文案（逻辑不变） |

## 4. 调用

与 v2 相同：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass `
  -File docs\programdb\tools\verify-rawkey-read.ps1 `
  -Database <baseline>\db.1.gbf `
  -Tables 'Symbols,Fragment Table0,Module Table0,Trees,Bookmarks0,Relocations,Comment History,...' `
  -Project <project-root> -Program notepad++.exe `
  -Evidence docs\programdb\evidence\ls8-m1\<run-id> `
  -StoredKeys
```

Linux CI 等价：

```bash
"$GHIDRA_HOME/support/analyzeHeadless" ... \
  -postScript TableRawDigest.java storedkeys "<tables>" | tee headless.log
grep -q 'RESULT: PASS' headless.log || exit 1
```

## 5. 未验证项

- 本沙箱无 JDK/Ghidra/`.gbf`，Java 脚本未编译未运行；v3 的 PASS 行以最后一次同库
  新旧对比为准。
- 本沙箱无 PowerShell，wrapper 未语法解析或执行；仅改注释与错误文案。
- 未跑 shell32；只针对 npp。

## 6. 交付

| 文件 | 说明 |
|---|---|
| `storedkeys-oracle-v3.patch` | 仅两个脚本，基于 `a58a482c`，`git apply --check` 通过 |
| `REPORT-v3.md` | 本文件 |

- patch sha256：`913e1122b5f2926f9b18c80db94d28bbbaf312dea065a1b0689bac0ddbd3faf5`
- 报告 sha256：由交付回执给出
- 未 push、未合并。
