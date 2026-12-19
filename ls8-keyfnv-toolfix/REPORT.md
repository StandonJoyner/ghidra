# LS-8 M1 工具侧修正：`TableRawDigest` 可选存储编码

- 基线：master `a58a482c0fb38c19123e14aba781775101a190e8`
- 分支：`ls8-keyfnv-toolfix`（本地，非 detached HEAD）；提交 `623e46d5`
- 范围：只改脚本 `Ghidra/Framework/DB/ghidra_scripts/TableRawDigest.java` 与
  `docs/programdb/tools/verify-rawkey-read.ps1`；**未改产品代码**，未改 native/ABI
- 未 push、未合并、未改 master

## 0. 结论与背景

M1 判定已闭环：6 张 `0x34` 表的 Java oracle 与内核差在**键编码**——oracle 用
`getBinaryData(value) + getBinaryData(pk)`（无 4 字节长度前缀、无 64 字节截断），
内核返回 `IndexField.write` 的全存储编码。本 patch 给 oracle 增加一条**显式启用**的
存储编码路径，默认行为不变。

## 1. 改动

### 1.1 `TableRawDigest.java`

新增脚本参数 token `storedkeys`（裸 token，与既有 `keys<n>` 同级）：

```
-postScript TableRawDigest.java storedkeys "Symbols,Fragment Table0,..."
```

- 存储模式遍历 `table.indexFieldIterator(column)`，拿到索引里真实的 `IndexField`，
  对每个 key 调用**生产代码** `Field.length()` + `Field.write(Buffer, int)`：
  在调用者提供的 `byte[]` 上包一个 `DataBuffer` 子类，`write` 直接写进去。
  4 字节大端长度前缀、值、pk、以及 `IndexField` 的 64 字节截断全部由生产 codec 决定，
  脚本不再手写任何键布局。
- `Field.length()` / `Field.write(...)` 是 `db` 包内 package-private，脚本在默认包，
  因此通过 `getDeclaredMethod` + `setAccessible` 反射调用。反射面只有这两个方法；
  `Buffer` 实现用 `DataBuffer` 的 protected 构造器子类化，不反射。
- 输出格式完全不变：仍是
  `DIGEST <name>#<column> count=<n> keyfnv=<hex16> bodyfnv=<hex16>`；
  `KEY` 行在存储模式下打印存储字节。
- 存储模式会在脚本日志打一行 `# storedkeys=1 encoding=db.IndexField.write`；
  `#` 开头，`verify-rawkey-read.ps1` 的 `DIGEST ` 过滤和 `dbdump --verify` 的 oracle
  解析都会忽略，不会污染结果。
- **默认（不传 `storedkeys`）走原代码路径，逐字节未改**：仍是
  `indexIterator(column)` + `indexKey(rec, column)`（`getBinaryData` 组合）。

### 1.2 `verify-rawkey-read.ps1`

新增开关 `[switch]$StoredKeys`：

- 开启时：
  - 只允许配合 `TableRawDigest.java`（`TableRawRowDigest.java` 未实现该 token，直接抛错）；
  - 把 `storedkeys` 作为**独立的** `-postScript` 参数追加在脚本名之后、表名之前
    （`$scriptArgs = @('storedkeys', (Quote $Tables))`，再 `+` 到 `$headlessArgs`）；
  - oracle 首行 provenance 追加 ` storedkeys=1`（`dbdump` 的 provenance 解析忽略未知键，
    旧工具仍可读）；
  - `verify.txt` 追加 `stored-keys: 1` 与 `headless: <完整命令>`。
- 关闭时：
  - `$scriptArgs` 只含 `(Quote $Tables)`，`$headlessArgs -join ' '` 与改动前逐字符相同；
  - provenance 不追加任何内容；
  - `verify.txt` 不追加新行。
  即现有 LS-4/A12 调用**行为与产物完全不变**。

## 2. 存储编码与 `IndexField.write` 的对应点

| 环节 | 生产代码 | 结果 |
|---|---|---|
| 组合键 | `IndexField.write`（`IndexField.java:111-114`）= `indexedField.write` + `primaryKey.write` | 变长值为 `[i32 len][value]`，定长值原样，随后 pk |
| 长度前缀 | `StringField.write`（`StringField.java:108-114`）：`putInt(offset,len)` 后写 bytes；null 写 `-1` | 大端 4 字节 |
| 截断 | `IndexField` 构造器（`IndexField.java:42-56`），`MAX_INDEX_FIELD_LENGTH=64`；`StringField.truncate`（`:197-202`）保留 60 个字符 | 与内核节点里的值一致 |
| 键长 | `Field.length()`（`Field.java:387`；`IndexField.length()` = 索引值长 + pk 长） | 用生产方法取长度，不猜 |
| 内核侧 | `FieldLeaf::key`（`fieldnode.rs:164-185`）返回节点原字节；`native_reader` 直接 hash | 与 `write` 输出一致 |

说明：`LegacyIndexField.isVariableLength()` 恒为 true，但 `write` 继承 `IndexField.write`
**不写**前缀。因此不能用「`getBinaryData().length + 4`」推算长度；本实现调用生产的
`length()` / `write()`，`0x80` 这类键也不会错。

## 3. M1 的 verify 调用（显式启用）

### 3.1 Windows / 现有 `verify-rawkey-read.ps1` 路径

```powershell
powershell -NoProfile -ExecutionPolicy Bypass `
  -File docs\programdb\tools\verify-rawkey-read.ps1 `
  -Database <baseline>\db.1.gbf `
  -Tables 'Symbols,Fragment Table0,Module Table0,Trees,Bookmarks0,Relocations,Comment History' `
  -Project <project-root> -Program notepad++.exe `
  -Evidence docs\programdb\evidence\ls8-m1\<run-id> `
  -StoredKeys
```

`-Tables` 必须是**主表名**（脚本会按 `getIndexedColumns()` 展开成 `Symbols#0` 等）。
其余参数与 M1 原调用一致；只有 `-StoredKeys` 是新增的。

### 3.2 Linux CI 直接 headless（等价命令）

```bash
"$GHIDRA_HOME/support/analyzeHeadless" "$PROJECT_DIR" "$PROJECT_NAME" \
  -process "notepad++.exe" -noanalysis -readOnly \
  -scriptPath "$REPO/Ghidra/Framework/DB/ghidra_scripts" \
  -postScript TableRawDigest.java storedkeys \
  "Symbols,Fragment Table0,Module Table0,Trees,Bookmarks0,Relocations,Comment History"

# oracle 行过滤与旧流程相同：只保留 "DIGEST " 行，丢掉 count=0；
# 然后在同一 .gbf 上跑内核腿：
"$DBDUMP" "$GBF" --verify "$ORACLE"
```

关键参数是 `-postScript TableRawDigest.java storedkeys "<tables>"`：
`storedkeys` 必须与表名是**两个独立 argv**；不要拼成
`"storedkeys <tables>"` 一个参数，否则脚本会把它当表名。

### 3.3 M1 重跑预期

- 6 条 FAIL（`Symbols#0`、`Symbols#10`、`Fragment Table0#0`、`Module Table0#0`、
  `Trees#0`、`Bookmarks0#1`）应全部转为 PASS：oracle 的 `keyfnv` 现在等于
  `IndexField.write` 存储字节的 hash，与内核 `java_keyfnv1 == native_keyfnv` 一致。
- `Relocations#0`、`Comment History#0` 仍 MATCH：它们是 `0x33`，存储编码与旧组合完全相同，
  oracle digest 不会变。
- `Symbols#9`（若在 32 表集合内）同样应转 PASS；空表仍按 `count=0` 丢弃。
- 32/32 PASS，`order=0`。

## 4. 旧口径保留理由

1. **历史证据可复现**：LS-4 M1（90,007 键）与 A12 的 oracle 文件都是旧组合口径；
   若把默认改成存储编码，旧 oracle 无法用同一工具重新生成，历史报告失去可复现性。
2. **两条独立检查**：旧路径从**主表记录**重组键（`indexIterator`），存储路径读**索引条目**
   （`indexFieldIterator`）。保留两者可以区分「索引条目与主表值不一致（陈旧索引）」
   与「索引本身读错」——只有一条路径时这类问题会被掩盖。
3. **格式变更很新**：DA130/131 在 2026-12-11 才把内核读侧改回全存储编码；
   旧口径是当时 oracle 的既定语义，不能静默替换。

## 5. 未验证项

- 本沙箱无 JDK/Gradle，`TableRawDigest.java` **未编译**；无 Ghidra/项目/`.gbf`，**未实际运行**。
  以推送后的 M1 预演为准。
- 本沙箱无 PowerShell，`verify-rawkey-read.ps1` **未做语法解析或执行**；已人工核对
  `$scriptArgs`/`$headlessArgs` 的拼接与 PowerShell 数组语义。
- 反射依赖 `db` 包在 unnamed module（Ghidra 脚本类路径）。若未来 Ghidra 改为模块化运行，
  `setAccessible` 会抛 `InaccessibleObjectException`，脚本会明确失败而不是静默退回旧口径。
- 未跑 shell32（无该语料/库）；本报告只针对 npp。

## 6. 交付

| 文件 | 说明 |
|---|---|
| `storedkeys-oracle.patch` | diff-only，基于 `a58a482c`，已在干净导出树上 `git apply --check` 通过 |
| `REPORT.md` | 本文件 |

- patch sha256：`a8b30ea8ce1e6616957a4655ff66ba6494e3ff626c7261798c01742d89e65e77`
- 报告 sha256：由交付回执给出（自引用会改变哈希）
- 分支 `ls8-keyfnv-toolfix`，提交 `623e46d5`；未 push、未合并、未改 master。
