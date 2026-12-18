# LS-5c M1c — 构造负载双腿（Java oracle vs kernel）

状态：**NOT RUN LOCALLY**。本沙箱是 Linux 且没有 JDK 25 / `ghidra_native.dll`，
只完成测试入口、证据脚本与静态清单；digest/rows 由 CI native 环境生成，以 CI 为准。

## 1. 依赖判定（先判定后动手）

结论：**M2 产品接线之前可以跑**，但这是**测试夹具级绑定**，不是产品接线。

| 表 | 键 | M1c 可用的路径 | 是否需要 M2 |
|---|---|---|---|
| `Function Definitions` | Long `0x03` | `Table.putRecord` → 既有 `NativeTableStorage`（LS-5a/b 已接线） | 否 |
| `Function Parameters` | Long `0x03` | 同上 | 否 |
| `Calling Conventions` | Byte `0x00` | M1 `NativeFieldKeyTable.put(keyBytes, body)`（type-6 FixedVar） | 否，测试用反射直接调用 |

关键事实：

- M1 的 `DataTypeSignatureNativeRowSwitch` 只有分类能力，**没有生产绑定点**
  （`grep DataTypeSignatureNativeRowSwitch` 仅命中自身与单测）。M1c 在测试里显式调用
  `forSchema` 做分类断言，再由测试选择 writer；M2 才把这条分支放进 adapter。
- `NativeFieldKeyTable` 是 `db` 包 package-private，M1c 测试位于
  `ghidra.program.database.data`，因此用与 LS-5b 相同的反射方式访问（`setAccessible`），
  不新增产品 API、不改 ABI。
- 长键两表在当前 native 构建下已由 `NativeTableStorage` 接管；不需要 M2 的
  signature switch 接线。
- `Calling Conventions` 的 kernel 写入只发布新 root，不更新 `TableRecord` 的
  record count / max key。M1c 的行数从 iterator 统计，**不**用
  `Table.getRecordCount()` 断言；M2 欠这笔账。
- M1 已知边界不覆盖：type-6 满叶分裂未实现；变长记录超过约 1014 字节内联上限被拒。
  本负载 3 行短名，测试内断言 `body.length < 1000` 且总 body < 2000，避免误触边界。

若必须“开关在真实 adapter 代码里 gate writer”才算数，则依赖顺序是
**M2 接线 → M1c**；当前测试不采用这个更窄的口径，原因见上：M1 的 switch 明确只交付
binding point，M2 才接线，M1c 的职责是先用夹具证明三表负载可双腿编码。

基线影响：新增 1 个 JUnit。native CI 跑为 1 test 全绿；Java-only 全量跑会因
`assumeTrue` 为 1 skipped。合并后 `:SoftwareModeling:test` 的
takes/skipped 基线需重钉（当前 1176/3 → 至少 +1），不能直接拿旧基线做非退化对比。

## 2. 测试入口

`Ghidra/Framework/SoftwareModeling/src/test/java/ghidra/program/database/data/SignatureClusterRecordDiffTest.java`

测试做四件事：

1. Java 腿：四开关全关，三表全部走 Java 路径，CC 用 Java `FixedKeyVarRecNode`。
2. Native 腿：`ghidra.db.nativeDataTypeSignatureRowCodec.enabled=true` +
   `nativeTable` / `nativeBufferMgr` / `nativeManaged` 三开关；FD/FP 走
   `NativeTableStorage`，CC 反射调用 `db.NativeFieldKeyTable.put(byte[], byte[])`
   并按返回 root 调 `Table.updateRootBufferIdFromNative`。
3. 两腿都经 Java `Table.iterator()` 读回，输出 raw row（`table|keyHex|bodyHex`）、
   可读字段行与 SHA-256 digest；CC 键序断言 `ff, 02, 03`（Java 有符号序）。
4. 空表形状：建表后未写行前记录 schema version、key type、encoded field types、
   root、iterator 行数、mirror count，两腿逐行比较。

## 3. CI 运行命令（Windows，run 50337185678 同口径）

```powershell
# 1) 构建并暂存模块 DLL
cargo build --release --manifest-path native/ghidra-native/Cargo.toml
New-Item -ItemType Directory -Force Ghidra/Framework/DB/build/os/win_x86_64 | Out-Null
Copy-Item native/ghidra-native/target/release/ghidra_native.dll `
  Ghidra/Framework/DB/build/os/win_x86_64/ghidra_native.dll -Force

# 2) 只跑 M1c；两个 init 脚本必须同时挂。
#    native-mem 的 Test.doFirst 负责写 build-id 资源并设置 DLL 路径；
#    native-table-module 负责 table engine 与模块 DLL。
.\gradlew.bat :SoftwareModeling:test `
  --tests "ghidra.program.database.data.SignatureClusterRecordDiffTest" `
  -I docs/programdb/tools/native-mem.init.gradle `
  -I docs/programdb/tools/native-table-module.init.gradle
```

`native-mem.init.gradle` 打开 buffer/managed 与 build-id 闸，
`native-table-module.init.gradle` 打开 table engine 并指向同一模块 DLL。测试自己设置
signature switch，无需额外 `-D`。

测试默认写入
`docs/programdb/evidence/ls5c-signature/20261219-m1c/`（从 `user.dir` 向上找
`settings.gradle` 定位仓库根）；也可用测试 JVM 的
`-Dls5c.m1c.evidenceDir=<绝对路径>` 覆盖。

## 4. 证据文件

测试运行后写入（PASS/FAIL 都写，便于红跑留证）：

| 文件 | 内容 |
|---|---|
| `rows-java.txt` / `rows-native.txt` | raw row：`table|keyHex|bodyHex`；bodyHex 为 Java 读回记录经 `DBRecordCodec.encode` 的规范 body |
| `fields-java.txt` / `fields-native.txt` | 可读字段行 |
| `digest-java.txt` / `digest-native.txt` | SHA-256 + 总行数 |
| `empty-shape-java.txt` / `empty-shape-native.txt` | 三表空表形状 |
| `summary.txt` | PASS/FAIL、开关、DLL、行数、digest、CC 键序 |

静态文件：`store-manifest.json`（负载定义，无 `.gbf`）与 `source-hashes.json`（源哈希）。
`.gbf` / project / 临时工程不入库；本次为内存 `DBHandle`，不落 `.gbf`。

## 5. 未跑项

- 本地未跑：无 JDK 25，无法 `javac`/Gradle；无 Windows DLL。
- CI：run `50358191732` 已跑，暴露夹具 `-101`；本 patch 修复后需同口径重跑以生成
  digest/rows。
- 未覆盖：type-6 满叶分裂、>~1014 字节变长记录、M2 adapter 接线、
  switch-off 生产回滚（M1c 只做夹具双腿）。

## 6. 根因与修正（run 50358191732）

`SignatureClusterRecordDiffTest.nonKeyFieldTypes()` 原实现：

```java
byte[] all = (byte[]) invokeMethod(encoded, schema);
return Arrays.copyOfRange(all, 1, all.length);
```

根因：`Schema.getEncodedFieldTypes()` 只遍历 `fields`（body 列），不含 key 列
（`db/Schema.java:472-489`）。CC 的 `Name:String` 本来只有 `[0x04]`，切片后变成
`[]`；`gn_table_open` 的 `parse_schema` 因此得到 `fixed_length=Some(0)`，
`fieldkey_write_in` 选 `FkMode::Fixed{record_length:0}`，`insert_fixed_key` 对非空
body 的长度校验失败，返回 `-101`。产品先例 `NativeTableStorage.java:645` 原样传
`getEncodedFieldTypes()`。

修正：`nonKeyFieldTypes()` 直接返回 `getEncodedFieldTypes()`，去掉切片。CC 现在得到
`[0x04]`，`parse_schema` 判为 variable length（`None`），`fieldkey_write_in` 选
`FkMode::FixedVar`（type 6）。

影响范围核对：

- FD/FP 不调用 `nonKeyFieldTypes()`；它们走 `NativeTableStorage`，后者一直原样传
  `getEncodedFieldTypes()`。FD/FP 的 10/6 个 body 列不变。
- `emptyShape()` 也直接调 `getEncodedFieldTypes()`，原本就没有切片；生成的
  `empty-shape-*.txt` 中 CC 的 `fieldTypes=0x04` 是正确值。
- `store-manifest.json` 的 CC `fieldTypes` 当时按“key+body”记成了
  `["0x00","0x04"]`；正确值是 `["0x04"]`。本 patch 修正该静态条目；运行时权威值仍是
  `empty-shape-*.txt`。
- 除 `nonKeyFieldTypes()` 外无其他代码依赖被切过的数组。

内核不改：`FkMode::Fixed{record_length:0}` 对零列索引表是正确的既有语义；
`insert_fixed_key` 拒绝非空 body 也是 type-7 长度校验的本职。把内核放宽会混淆
type-6/type-7 的边界，并让空体索引表失去校验保护。产品侧 `NativeTableStorage` 已按
`getEncodedFieldTypes()` 正确传参，ABI 不需要动。

基线口径不变：native-enabled / `cargo build --release` / 模块 DLL /
`native-mem.init.gradle` + `native-table-module.init.gradle` / run `50337185678`；
本修复只改测试夹具与证据，不改构建、init 或基线数字。run `50358191732` 是暴露该
夹具 bug 的失败跑，修复后需同口径重跑 M1c 以生成 digest/rows。
