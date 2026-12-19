# LS-8 M1 工具补丁 v2：`storedkeys` 逐行构造存储编码键

- 基线：master `a58a482c0fb38c19123e14aba781775101a190e8`
- 分支：`ls8-keyfnv-toolfix`（本地，非 detached HEAD）；v2 提交 `1073e0a4`
- 范围：只改脚本 `Ghidra/Framework/DB/ghidra_scripts/TableRawDigest.java` 与
  `docs/programdb/tools/verify-rawkey-read.ps1`；**未改产品代码**
- 未 push、未合并、未改 master

## 0. v1 为什么不可用

v1 的 `storedkeys` 走 `Table.indexFieldIterator(int)`。该方法返回的是**唯一索引值迭代器**
`FieldIndexTable$IndexFieldIterator`，其构造器对变长索引列直接抛异常：

```java
// FieldIndexTable.java:512-515
if (primaryTable.getSchema().getField(indexColumn).isVariableLength()) {
    throw new UnsupportedOperationException(
        "Due to potential truncation issues, operation not permitted on variable length fields");
}
```

`0x34` 正是变长索引，所以 v1 只跑完 `Categories#1`（`0x33`）就中断，六张目标表没有 digest。
更糟的是 analyzeHeadless 对脚本异常仍可能退出 0，CI 只看到「表数不足」而不是失败。
旧口径同一文件 26 PASS / 6 FAIL 已复现，说明数据与旧路径都没问题。

## 1. v2 改动

### 1.1 `TableRawDigest.java`

- **不再使用** `indexFieldIterator(int)`。`storedkeys` 与默认路径一样用
  `table.indexIterator(column)` **逐行**取 `DBRecord`，从每行拿
  `(rec.getFieldValue(column), rec.getKeyField())`。
- 每行构造一个**生产** `db.IndexField`：

  ```java
  Object indexField = indexFieldConstructor.newInstance(value, primaryKey);
  int length = (int) lengthMethod.invoke(indexField);
  byte[] bytes = new byte[length];
  writeMethod.invoke(indexField, new ArrayBuffer(bytes), 0);
  ```

  `IndexField` 构造器负责 64 字节截断（`IndexField.java:42-56`），
  `length()`/`write()` 负责 `4B 大端长度前缀 + 值 + 8B pk`（`IndexField.java:111-114`、
  `StringField.java:108-114`）。脚本不重复实现布局，等价于
  `Ls8IndexKeyfnvProbeTest` 的 `key1`。
- 反射面仅三处：`db.IndexField` 的 package-private 构造器、`Field.length()`、
  `Field.write(Buffer,int)`；`Buffer` 用 `DataBuffer` 的 protected 构造器子类
  `ArrayBuffer` 提供，不反射。
- 默认路径（不传 `storedkeys`）**逐字节未改**：仍是 `indexIterator` + `indexKey(rec,column)`
  （`getBinaryData(value)+getBinaryData(pk)`）。
- `LegacyIndexField` 只覆盖 `isVariableLength()`，`length()`/`write()` 继承自 `IndexField`，
  因此直接构造普通 `IndexField` 对 `0x84`/`0x80` 也字节一致。

### 1.2 失败守卫（要求 3）

`storedkeys` 模式下脚本末尾输出：

```
RESULT: PASS tables=<n> digests=<n>
```

或

```
RESULT: FAIL tables=<n> digests=<n> expected=<n> errors=<n>
RESULT: FAIL reason=<table>#<col>: <exception>
...
```

规则：

- `expected` = 所有存在且带索引的请求表的 `getIndexedColumns().length` 之和；
- 每个列单独 `try/catch`，异常打印 `ERROR <table>#<col> ...` 并继续，最后计入失败；
- 表不存在、无索引列、`expected==0`、`digests != expected` 都判 FAIL；
- 没有表名参数时（`storedkeys` 单独出现）也打印 `RESULT: FAIL reason=no-tables`。

`verify-rawkey-read.ps1` 在 `-StoredKeys` 下**强制要求 `RESULT: PASS`**，否则抛异常
（PowerShell `throw` → 非零退出），不再依赖 analyzeHeadless 的退出码：

```powershell
$resultLines = @($headlessLog -split "`r?`n" | Where-Object { $_ -match 'RESULT: (PASS|FAIL)' })
if (-not ($resultLines -match 'RESULT: PASS')) { throw (...) }
```

默认（不传 `-StoredKeys`）不检查 `RESULT`，参数串、oracle、`verify.txt` 与旧行为一致。

## 2. M1 精确调用

### 2.1 Windows / 现有 wrapper（推荐，带守卫）

```powershell
powershell -NoProfile -ExecutionPolicy Bypass `
  -File docs\programdb\tools\verify-rawkey-read.ps1 `
  -Database <baseline>\db.1.gbf `
  -Tables 'Symbols,Fragment Table0,Module Table0,Trees,Bookmarks0,Relocations,Comment History' `
  -Project <project-root> -Program notepad++.exe `
  -Evidence docs\programdb\evidence\ls8-m1\<run-id> `
  -StoredKeys
```

### 2.2 Linux CI 直接 headless（等价，必须自行检查 RESULT）

```bash
set -euo pipefail
"$GHIDRA_HOME/support/analyzeHeadless" "$PROJECT_DIR" "$PROJECT_NAME" \
  -process "notepad++.exe" -noanalysis -readOnly \
  -scriptPath "$REPO/Ghidra/Framework/DB/ghidra_scripts" \
  -postScript TableRawDigest.java storedkeys \
  "Symbols,Fragment Table0,Module Table0,Trees,Bookmarks0,Relocations,Comment History" \
  | tee headless.log

grep -q 'RESULT: PASS' headless.log || { echo "storedkeys failed"; exit 1; }
grep '^.*DIGEST ' headless.log | sed -E 's/^.*(DIGEST .+)$/\1/' > oracle.txt
"$DBDUMP" "$GBF" --verify oracle.txt
```

注意：

- `storedkeys` 与表名必须是**两个独立 argv**；不要合并成一个参数。
- analyzeHeadless 可能对脚本异常仍退出 0，所以**必须**以 `RESULT: PASS` 为准；
  wrapper 的 `-StoredKeys` 已内建该检查。
- `-Tables` 用主表名，脚本会按 `getIndexedColumns()` 展开成 `Symbols#0` 等。

## 3. M1 重跑预期

- 6 张 `0x34`：`Symbols#0`、`Symbols#10`、`Fragment Table0#0`、`Module Table0#0`、
  `Trees#0`、`Bookmarks0#1` → **全部 PASS**（oracle `keyfnv` = 内核存储字节 hash）。
- `0x33` 对照：`Relocations#0`、`Comment History#0` → **仍 MATCH**，digest 不变。
- 32/32 PASS，`order=0`。
- 脚本应打印 `RESULT: PASS tables=<n> digests=<n>`；若仍缺表或抛异常，wrapper 非零退出，
  不会出现「headless 返回 0 但只产出部分 digest」。

## 4. 旧口径保留理由

1. LS-4 M1（90,007 键）与 A12 oracle 都是旧组合口径，默认不改才能原样复现。
2. 旧路径从主表记录重组键、新路径同样逐行取 `(value,pk)` 但按存储编码编码；
   两者并存可区分「主表值/索引条目不一致」与「编码口径不同」。
3. DA130/131 的存储格式变更很新，不能静默替换历史 oracle 语义。

## 5. 未验证项

- 本沙箱无 JDK/Gradle/Ghidra/项目/`.gbf`：`TableRawDigest.java` **未编译、未运行**；
  M1 重跑以推送后的预演为准。
- 本沙箱无 PowerShell：`verify-rawkey-read.ps1` **未语法解析、未执行**；已人工核对
  `$scriptArgs`/`$headlessArgs` 拼接与 `RESULT` 检查逻辑。
- 反射依赖 `db` 包位于 unnamed module；若未来模块化运行，`setAccessible` 会抛
  `InaccessibleObjectException`，脚本会失败而非静默退回旧口径（符合「不谎报」）。
- 未跑 shell32（无该语料/库）。

## 6. 交付

| 文件 | 说明 |
|---|---|
| `storedkeys-oracle-v2.patch` | 仅含两个脚本文件，基于 `a58a482c`，`git apply --check` 通过 |
| `REPORT.md` | 本文件 |

- patch sha256：`65df72030a52a17c2dd87a209e293667a3eb09ea4f1e246fe70a6104440fefc9`
- 报告 sha256：由交付回执给出
- 分支 `ls8-keyfnv-toolfix`，v2 提交 `1073e0a4`；未 push、未合并。
