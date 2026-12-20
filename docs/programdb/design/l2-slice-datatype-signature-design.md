# `LS-5c` 片设计：DataType 签名簇子片（`program.database.data` c 子拆分）

> 依据：DA64（L2 = 业务域纵向迁移）、DA67（LS 编号与片内 M1/M2/M3）、DA148（LS-5 七片发号登记、
> §1010 行「Calling Conventions/DataTypeManager 两表 reader 支持为内核前置任务」）、DA157（LS-5a 立项，
> 三子片分开立项）、DA165（LS-5a 关账）、DA169（LS-5b 关账）、DA170（本片发号，2026-12-14）、
> 用户 2026-12-14 裁定（「发号 LS-5c 签名簇，但先只做内核前置（非长键表打开）」）。
> 前置实测见摸底底稿 `docs/programdb/design/l2-slice-datatype.md` §1/§4/§5。
> **状态：已立项（DA170，2026-12-14）；M0 内核前置已完成（本单，证据见 §2.4）；M1/M2/M3 已关账（DA213，2026-12-19）。**
> Settings 四表（含两个 `* Names` 伴随表）单列 `LS-5d`（DA221），本片不预占。

## 0 一句话

签名簇三表 = `Function Definitions` + `Function Parameters`（长键表，两语料 `-noanalysis` 基线 **0 行**）
+ `Calling Conventions`（**域内唯一非长键主表**：`key=0x00` ByteField 单字节键，两语料同样 **0 行**）。
三表都「已经在内核表引擎里服务」，本片要证的是**逐表行等价**；而本轮先把它的前置打掉：
内核**能不能打开并读对**一张非长键表——结论是「打开」早已具备（LS-4 `M1` 落地的 `key_shape` 判定，
`reader_can_open` 对 `0x00`/`0x04` 均返回 true），缺的是**「读对了」的对照口径**（Java 侧没有原始键行
摘要脚本，Rust 侧 `digest()` 的非长键分支从未进过对拍）。本轮补的正是这条口径：构造语料 + Java 原始键
行 oracle + Rust `dbdump --verify` 对拍，两语料 PASS（§2.4）。

## 1 范围（三类清单）

行数为 2026-12-14 当前工作树实测（`dbdump --list`，npp `db.4.gbf` / shell32 `db.1.gbf`，`-noanalysis` 基线）。

| 表 | 行数（npp / shell32） | 键 | 字段 | adapter（最新版） |
|---|---:|---|---|---|
| `Function Definitions` | **0 / 0**（`root=-1`） | LongField（`key=0x03`） | 10（Name, Comment, Category ID, Return Type ID, Flags, Call Conv ID, Source Archive ID, Source Data Type ID, Source Sync Time, Last Change Time） | `FunctionDefinitionDBAdapterV2.java:41-46`（`getRecords:127`） |
| `Function Parameters` | **0 / 0**（`root=-1`） | LongField（`key=0x03`） | 6（ParentId, DtId, Name, Comment, Ordinal, DtLength） | `FunctionParameterAdapterV1.java:39-43`（`getRecords:96`） |
| `Calling Conventions` | **0 / 0**（`root=-1`） | **ByteField（`key=0x00`）** | 1（Name:String；`V0_CALLING_CONVENTION_NAME_COL=0`） | `CallingConventionDBAdapterV0.java:43-44`（id 分配 `:140-170`） |

- 三表各带少量索引 backing table（`key=0x33`，`Function Definitions#2`/`#7`、`Function Parameters#0`），
  LS-4 `M1` 后逐字节可读，本片不重复取证，沿用 LS-4 证据。
- **本片不含**：`DataTypeManager`（StringField 键的版本表，归 a 子片「版本表」只读对拍口径）；
  `merge`/`Transformer`/`IDConverter`/`Utilities`（出片）；Settings 四表（单列 `LS-5d`，DA221）。
- 三表两语料均 0 行 ⇒ **判据⑤对它们只能验「空表形状等价（ver/root=-1/rows=0）」**，行编解码往返
  须以构造负载兜底（同 Typedefs 的既有裁定，片设计 §8）。

## 2 前置实测（本轮 M0 的全部结论）

### 2.1 「能打开」不是缺口

`native/ghidra-native/src/db/btree/fieldkey.rs:93 key_shape` 对 `0x00`（ByteField）返回 `Fixed(1)`、
对 `0x04`（StringField）返回 `Var{pk_len:None}`；`native_reader.rs:142 reader_can_open` 就由它判定。
两语料现行实测 `Calling Conventions ver=0 root=-1 key=0x00 rows=0 reader=ok`
（旧证据 `evidence/l2-mem/20261209-n8/*/tables.txt:39` 仍是 `reader=unsupported`，那是 LS-4 `M1`
落地**之前**的快照，已过期，不得再引用作现状）。`dbdump --list` 对非长键表走 `rows_raw`，空表正常报 0。

### 2.2 「读对」才是缺口

- Rust `native_reader.rs:430 digest()` 已有非长键分支：键按节点原始字节入 FNV，体按列长度前缀+值入 FNV。
  该分支**从未与 Java 对拍**过（LS-4 `M1` 的对拍对象是索引 backing table 的**复合键**，
  `TableRawDigest.java` 只挖 `getIndexedColumns()` 的次级索引）。
- Java 侧 `TableDigest.java` 用 `DBRecord.getKey()` 取键——**只对长键有定义**；直接拿它对
  `Calling Conventions` 跑会把每行的键都哈希成 0 而「静默通过」。故本轮新增
  `Ghidra/Framework/DB/ghidra_scripts/TableRawRowDigest.java`：键改用
  `DBRecord.getKeyField().getBinaryData()`，体哈希与 `TableDigest.java` 逐字节同形
  （4 字节大端长度，null 为 `-1`，再值字节，按 schema 序）。对长键表它哈希的就是同样 8 个大端字节，
  因此是新口径的超集，不另立第二套语义。

### 2.3 键序：`ByteField` 是有符号比较（已裁定，登记为风险）

`db/ByteField.java:132 compareTo` 与 `:144 compareTo(DataBuffer,int)` 都用 **Java 有符号 byte** 比较，
所以 Java B+ 树把 `0xff` 排在 `0x00` 之前；而 Rust `table.rs:90 KeyOrder::for_key_type(0x00)` 声明
`components = [(1,false)]`（**无符号**）。实测影响：顺序读走叶链（不依赖比较），两语料实测行序均为
`ff, 02, 03`，与 Java 同序，摘要同值——故**当前读路径无差**。风险在于将来若用 `bounds` 定位
（`open_cursor` 带界）做单行/区间读，无符号声明会与 Java 相反；在 M1 用它之前必须先把 `0x00` 的
`KeyOrder` 改成有符号，或证明界路径不经该比较。本单不改代码，仅登记。

### 2.4 前置证据（PASS，双语料）

工具链 `docs/programdb/tools/run-ls5c-rawtable-pair.ps1`：复制源工程 → `MakeCallingConventionCorpus.java`
（无 `-readOnly`，故行进落盘库）写入 `ls5c_alpha:2,ls5c_beta:3,ls5c_high:255` 三行 → 取保存产生的最新
`.gbf` → `TableRawRowDigest.java -readOnly` 出 Java oracle → `dbdump <db> --verify <oracle>` 判 PASS
（判定只在 Rust，脚本不按文本判）。

| 语料 | 库文件 | bytes | `DIGEST Calling Conventions` |
|---|---|---:|---|
| npp | `db.5.gbf` | 19939328 | `count=3 keyfnv=f91a401be4107d65 bodyfnv=7eddb2c8812a9911` |
| shell32 | `db.2.gbf` | 35045376 | `count=3 keyfnv=f91a401be4107d65 bodyfnv=7eddb2c8812a9911` |

两语料摘要**逐字节同值**（同一构造负载），原始行序同为 `key=ff` / `key=02` / `key=03`（= Java 有符号序）。
证据 `docs/programdb/evidence/ls5c-prereq/20261214-rawtable/{npp,shell32}/verify.txt` + `rawtable-oracle.txt`。
`Function Definitions`/`Function Parameters` 的 `count=0` 行被脚本按「0 行不证 reader」丢弃并记入报告
（`dropped:` 两行），不是静默跳过。

## 3 依赖理由（为何与 a/b 分开）

1. 键型不同：c 是域内唯一非长键主表，行编解码的字面语义（单字节键、无 `createKey` 种类合成）与 a/b 的
   长键 `datatype_id` 路径无关，开关缝也不同（`NativeTableStorage` 的 `put`/`decodeBody` 只对长键生效）。
2. 零行占比最高：三表两语料全 0，判据⑤的可用面最小（对比 b 子片五表有行、唯 Typedefs 零行）。
3. 前置独立：非长键读取路径是 c 的硬前置（契约 §495 原文），先行验证可避免与 codec 混在一起归因。

## 4 阶段

| 阶段 | 内容 | 状态 |
|---|---|---|
| `M0` | 内核前置：非长键表「打开 + 读对」取证（§2），Java 原始键行 oracle + 构造语料 + 双语料对拍 | **完成（DA170）** |
| `M1` | c 三表行编解码下沉内核骨架：独立开关（默认关）、`Function Definitions`/`Function Parameters` 长键路径复用 a/b 形态、`Calling Conventions` 单字节键编码/解码 + 键序裁定落地（§2.3） | **完成（2026-12-19，PR #6 合并 `b071a782`；M1c 夹具双腿证据 `evidence/ls5c-signature/20261219-m1c`，PR #7 合并 `405eeb23`）** |
| `M2` | 接线与回归：Java 壳 + Rust codec + `NativeTableStorage` 缝、`encodes()` 活性自证、`:DB:test`/`:SoftwareModeling:test` 非退化 | **完成（2026-12-19，裁定 A2/B1/C1/D1 见 §7.2；PR #8 合并 `ae92e19d`；非退化读数见 DA213）** |
| `M3` | 出口取证：三表构造负载 digest 差分对（0 行兜底）、跨引擎互读、trace、无 JVM 读、开关双腿 | **完成（2026-12-19，PR #9 合并 `bf5db8a8`；五条出口全绿，DA213）** |

## 5 出口判据（M3 验收）与停车

1. **行等价**：三表构造负载（含 `Function Definitions`→`Function Parameters` 父子、`Call Conv ID`
   回指 `Calling Conventions` 行）在 Java 腿与内核腿 digest 逐字节同；
2. **零行兜底**：两语料 0 行只验空表形状，行编解码由 §8 第 1 项构造负载背；
3. **跨引擎互读**：内核写入的库 Java 可读回同值，反向同；
4. **无 JVM 读**：`dbdump` 对落盘库三表可出摘要并与 Java oracle 一致（M0 已对 `Calling Conventions` 成立）；
5. **非退化**：锚点**以 `M1` 动工前复跑为准**；旁记 `84238e0d` 口径（native-enabled，takes/failures/errors/skipped）
   `:DB:test` **641/0/0/30**、`:SoftwareModeling:test` **1196/0/0/3**（DA220 钉正；复跑数字若变化，须先重钉基线再引用）。
   口径：`cargo build --release` 后暂存 `ghidra_native.dll`，JVM 侧挂 `native-mem.init.gradle` 与 `native-table-module.init.gradle`；
   **对比必须同口径**，换构建/init/run 口径须先重钉基线。
   历史读数（M1 前，run `50337185678`）：`:DB:test` 626/46/0/30、`:SoftwareModeling:test` 1176/1/0/3；
   其失败集明细（DB 46 = `DBFixedKeyIndexedTableTest` 22 + `DBIndexedTableTest` 22 +
   `DBFixedKeySparseIndexedTableTest#testFixedKeySparseIndex` 1 +
   `NativeCodeRowCodecTest#rollbackUndoRedoStayReadableThroughBothPaths` 1；SM 1 = `UnionDBTest#testDeleteMany`）
   已随 DB 批次 1–6 归零，原文作历史保留、**不再作锚点**（DA220）。
   裸口径（takes/failures/skipped）547/1/140（DB）与 1116/82/21（SM）合计 83 条失败均为环境缺失，不作基线。

**停车条件**：①非长键 `KeyOrder` 与实际树序在界读上被判为不一致且无法本轮修（§2.3）；②`Calling
Conventions` 行编解码需要扩 ABI（新增键形状以外的语义）；③任何要求改 `.gbf` 布局或翻已有开关默认的
设计；④构造负载无法覆盖 `Call Conv ID` 回指；⑤需要动 `DataTypeManager` 版本表或 Settings 四表。

## 6 风险

1. **键序有符号/无符号不一致（§2.3）**：M1 若用界读必须先修，否则错行。
2. **`Function Definitions`/`Function Parameters` 两语料 0 行**：判据只能靠构造负载，构造不真则判据空转。
3. **`Calling Conventions` id 分配上限 127**（`removeFirstAvailableKey` 到 `Byte.MAX_VALUE`）：构造负载写
   `0xff` 可测键序，但产品路径永不产生该行，结论只覆盖 reader 不含 adapter 语义。
4. **`Call Conv ID` 是跨表引用**（`Function Definitions` 的 Call Conv ID 列 → `Calling Conventions` 行键）：
   删除/替换传播口径须在 M1 定，不得默认「拒绝删除」以外什么都不写。
5. **函数签名的规范化**（参数名/注释/`varargs`/无返回）在 Java 侧是属性而非列：行级等价只覆盖列，不覆盖
   语义等价；本片只对行。

## 7 待勘定（M1 动工前须落字）与 preflight 裁定（2026-12-19）

问题清单（编号沿用，供下文引用）：

1. `Calling Conventions` 单字节键的行体编码在 `NativeTableStorage` 的哪条缝进入（长键路径整条不适用）。
2. `Function Definitions` 的 `Call Conv ID` 与 `Calling Conventions` 行键的引用完整性检查落点。
3. `ByteField` 键的 `KeyOrder` 是否改成有符号（§2.3），以及 `0x33` 索引表里 Byte 索引列是否同受其影响。
4. 构造负载的落盘形态（临时工程 vs 内存 `DBHandle`）与证据留档口径。

> `baseline anchor: 以 M1 动工前复跑为准`
> `84238e0d` 口径 `:DB:test` 641/0/0/30、`:SoftwareModeling:test` 1196/0/0/3（takes/failures/errors/skipped，DA220）；
> 历史读数（M1 前，run `50337185678`）与失败集、裸口径排除、「对比必须同口径」见 §5 第 5 条。

### 7.1 `M1` preflight 四项裁定（2026-12-19，只改文档，基线 `88518975`）

#### 7.1.1 `Calling Conventions` 单字节键行体走哪条缝（对应 §7 第 1 项、§4 `M1`）

**裁定：不复用 `NativeTableStorage`，复用 LS-3 字段键（field-key）缝；该缝当前只能写空体，M1 须补「定宽键 + 变长记录」分支。**

- `NativeTableStorage` 没有短键缝：白名单判据是 `DBRecordCodec.isSupported(schema)`（`NativeTableStorage.java:608-613,632`），后者首行 `if (!schema.useLongKeyNodes()) return false;`（`DBRecordCodec.java:242-245`）；`Table.selectNativeStorage` 对非长键表因此保持 Java B+ 树（`Table.java:146-179`）。即使绕过白名单，`open` 也把 key type 硬编码为 `Field.LONG_TYPE`（`NativeTableStorage.java:654`）；`put` 把 `record.getKey()` 当 `i64` 直传 `gn_table_put`（`:1428-1483`，键下传 `:1467-1472`），`decodeBody` 只服务同一长键 facade（`:1772-1805`）。ByteField 的 1 字节键进不去，也不应把两种键形态塞进同一个 facade。
- 现有短键缝（LS-3）：Java `NativeFieldKeyTable.open/put`（`NativeFieldKeyTable.java:88-146`）→ `gn_table_put_fieldkey`（`ffi_table.rs:880-930`；ABI 声明 `ghidra_native_db.h:1063-1066`）→ `table::put_fieldkey_body`（`table.rs:589-595`；内存/测试引擎此处是拒绝桩 `Err(illegal("field-key tables need the persistent engine"))`，生产构建由 `table.rs:1196-1197` 重导出到 `engine`）→ `engine::put_fieldkey_body`（`engine.rs:1075-1077`）→ `fieldkey_write_in`（`engine.rs:1321` 起）的 `FkMode::Fixed` 分支（`:1343-1355`）→ `fieldnode::insert_fixed_key`（`fieldnode.rs:1223-1250`）。
- 但 `FkMode::Fixed` 只写 7 型定长记录叶（`engine.rs:1365-1383`），`insert_fixed_key` 要求 `body.len() == record_length`（`fieldnode.rs:1231-1233`），否则 `LeafWriteError::Corrupt`；`parse_schema` 对非长键在扫描前直接返回 `None`（`ffi_table.rs:106-116`），`record_length` 落 0，所以现在只能写空体索引行（非空体会被 `Corrupt` 拒绝；`NativeFieldKeyTable.java:42-44` 亦自述 body 恒空）。`Calling Conventions` 是 1 列 String，`Schema` 判为变长（`Schema.java:72-92`），Java 选 `FixedKeyVarRecNode`（节点型 6；`FixedKeyRecordNode.java:496-506`、`NodeMgr.java:101-107`、`FixedKeyVarRecNode.java:73`），Rust 读侧已支持 6 型（`fieldkey.rs:131-138`、`fieldnode.rs:116-121,187-228`）但写侧未实现。
- **M1 复用点**：ABI 与引擎入口复用 `gn_table_put_fieldkey` + `fieldkey_write_in`，不新增导出、不改签名（body 指针/长度已在参数里），故 §5 停车条件第 2 条「扩 ABI」不触发。最小新增分支为 `FkMode::FixedVar`（叶型 6，条目 `[key][RecOff][Ind]`）+ `insert_fixed_var_key`（照 Java `FixedKeyRecordNode.putRecord`）；`parse_schema` 对非长键也需区分定长/变长（否则分不出 7 型与 6 型），且 Java 开表须把真实 `field_types` 传入（现 `NativeFieldKeyTable.open` 传 `NULL,0`，`NativeFieldKeyTable.java:103-104`）。Java 侧复用 `NativeFieldKeyTable` 的 FFM 绑定与根 id 记账，但须新增带 body 的 `put(keyBytes, body)`；**不得**复用 `FieldIndexTable`/`NativeIndexFieldIterator` 那条空体索引维护路（`FieldIndexTable.java:310-355`）。
- **decode 侧**：非长键表的行体在 M0 走 `native_reader::rows_raw` → `gn_table_raw_iter_*`（`native_reader.rs:355-377`），body 列解码在 `native_reader::decode_columns`/`Body`（`native_reader.rs:503,681`）；Java 产品读侧的短键缝同样是独立的 `NativeRawKeyCursor`（`NativeRawKeyCursor.java:184-236`，`gn_table_open` 传真实 keyType + `gn_table_raw_iter_*`），也不在 `NativeTableStorage`。M1 沿用这条读口径，不把 `NativeTableStorage.decodeBody` 拉进来。

#### 7.1.2 `Call Conv ID` 引用完整性落点（对应 §7 第 2 项、§10.5 范围 4）

**裁定：检查在壳侧「名字→id」解析处、编码前；M1 不新增内核存在性校验，也不新增删除原语；失败不改库（零副作用）。**

- Java 真相：`Calling Conventions` 只增不删——`CallingConventionDBAdapterV0` 自述「There is currently no method for removing an allocated calling convention name/ID」（`:51-53`），抽象适配器只有 get/add/name（`CallingConventionDBAdapter.java:88-120`），全仓无 `removeCallingConvention*`/`deleteCallingConvention*`。`Call Conv ID` 在写前解析/建行：建 Function Definition 走 `callingConventionAdapter.getCallingConventionId(...)` 再 `createRecord(...)`（`DataTypeManagerDB.java:3298-3303`），改约定走 `DataTypeManagerDB.getCallingConventionID(name, restrictive)`（`:3961-3988`；建行 `CallingConventionDBAdapterV0.java:139-168`），两条都在写 `Function Definitions` 行之前；改值落 `setByteValue`（`FunctionDefinitionDB.java:719-727`；列号 `FunctionDefinitionDBAdapterV2.java:36`）。
- 落点是**编码前**的壳侧解析，不是内核 codec、也不是写后校验：restrictive 未知名字在 `DataTypeManagerDB.java:3978` 抛 `InvalidInputException`，此前未建行、未写记录、未发事件，天然零副作用；非 restrictive 分配超限时 `CallingConventionDBAdapterV0.java:153-158` 返回 0（UNKNOWN）+ `Msg.error`，**不是异常、也不回滚 Function Definition 行**——M1 不得把它改成拒绝写。M1 也不得在 kernel 侧新增「行必须存在」的硬校验：`Call Conv ID` 合法域含哨兵 0（unknown）与 1（default），二者**没有对应行**（`CallingConventionDBAdapter.java:34-36`），按行存在校验会误拒。§10.3 不变量 2 / §10.5 范围 3 要求内核只存原值字节。
- 删除/替换传播（不得沿用脊梁默认）：适配器只有 get/add/name，**既无 delete 也无 update/改名入口**（`CallingConventionDBAdapter.java:88-120`；摸底稿 `l2-slice-datatype.md:94` 同结论），所以传播面本身就是空的。M1 保持 append-only、不新增删除/改名原语，即无悬空产生路径；若未来新增删除入口，按 §10.3 不变量 3 的形态放壳侧——在 `deleteStarted()`/编码之前只读扫描 `Function Definitions.CALL_CONV_ID_COL`，命中返回 `false`/逐项跳过，不抛受检 `DataTypeDependencyException`，零副作用（不写、不 bump mod count、不发事件）。若内核删除原语被绕过门直接调用，返回 `GN_E_ROW_INVALID` (-14) 且不写（`ghidra_native_db.h:130-133`）；M1 不实现该原语。
- 悬空读兜底：无行 id 由 `DataTypeManagerDB.getCallingConventionName` 归一成 `unknown`（`:3928-3944`），不抛异常；M1 codec 原值往返，不规范化、不补行。
- 与脊梁的区别：`Call Conv ID` 是**片内跨表**引用，不是 §10.3 跨片 `datatype_id` 删除门；不要复用 `addDataTypeToDelete`/`DataTypeDependencyException` 拒绝路径，也不要把 0/1 哨兵当悬空。对应 §10.3 不变量 3、§10.4 范围 4、§10.5 范围 3/4 与停车条件 4。

#### 7.1.3 `ByteField` `KeyOrder 0x00` 有符号化（对应 §7 第 3 项、§2.3）

**裁定：选（a）改为有符号。M1 写路径必经该比较，无法证明「界读不经该比较」。**

- Java：`ByteField.compareTo` 与 `compareTo(DataBuffer,int)` 都是 Java signed byte（`ByteField.java:132-141`、`:144-153`）。
- Rust 现状：`0x00 => [(1,false)]`（`table.rs:96-100`），`compare_component` 无符号分支（`:185-199`）。
- 为什么不是（b）：M1 写入 `fieldkey_write_in` 先取 `KeyOrder::for_key_type(0x00)`（`engine.rs:1328`），`insert_fixed_key` → `fixed_leaf_lower_bound` → `compare_keys`（`fieldnode.rs:1196-1219,1239-1240`）；保留无符号时写 `0xff` 会排在 `0x02` 之后，而 Java 树把 `0xff` 排最前，Java 重开按 signed 比较会错叶。M0 之所以 PASS，是因为它是**无界**叶链顺序扫（`engine.rs:3526-3527` → `field_iter.rs:173-184` 不 seek、`:205-250` 只走 next 链；`native_reader.rs:355-377`），`forward_verdict` 只在有 bound 时调用 `compare_keys`（`field_iter.rs:310-322`）。所以「界读不经比较」只覆盖 M0 只读无界扫描，覆盖不了 M1 写/界读。
- 最小改动（M1 执行，本单不做）：`table.rs:96-98` 注释 + 元组改为 signed（1 行代码 + 1 行注释），新增单测 `byte_key_orders_signed`（`0xff < 0x00 < 0x02`）；`compare_keys`/`compare_component` 不动。
- 影响评估：`0x00` 仅 `Calling Conventions` 使用（`fieldkey.rs:96-104` 的 `key_shape(0x00)=Fixed(1)`，单测 `:308`；产品代码中唯一 ByteField 主键，`CallingConventionDBAdapterV0.java:43`），LS-5a/LS-5b 的 `0x03/0x33/0x34/0x36` 不受影响。§7 第 3 项后半句按 `0x33` 提问，但三张 `0x33` 索引表（`Function Definitions#2/#7`、`Function Parameters#0`）的索引列都是 Long（`FunctionDefinitionDBAdapterV2.java:62-65`、`FunctionParameterAdapterV1.java:59-62`），无 Byte 分量，故不受本次改动影响；Byte 索引列实际在 `0x30/0x80`（`IndexField(Byte,Long)`），它们确有 Byte 分量，且 Java 经 `IndexField.compareTo` 委托 signed `ByteField.compareTo`（`IndexField.java:222-229`），Rust 现声明无符号（`table.rs:111-115,127-131`）——这是本片范围外的独立键序债务，M1 只登记不修，避免夹带。
- 验收：`cargo test --lib` 新测 + M0 双语料摘要不变（无界读不比较）+ M1 写 `ff/02/03` 后 Java `TableRawRowDigest` 同摘要。对应 §2.3、§5 停车条件 1、§6 风险 1。

#### 7.1.4 构造负载落盘形态与证据留档（对应 §7 第 4 项、§5 判据 1/3/4）

**裁定：选临时工程，不选内存 `DBHandle`。**

- 理由：M3 判据 1/3/4 需要同一份落盘 `.gbf` 被 Java 与 `dbdump` 共读。`new DBHandle()` 是内存 Java `BufferMgr`（`DBHandle.java:85-93`），`getNativeHandle()==0`，过不了 `NativeTableStorage.tryOpen` 与 `NativeFieldKeyTable.open` 的 native 门（`NativeTableStorage.java:64-72`、`NativeFieldKeyTable.java:94-97`），也不产 `.gbf`。内存 `DBHandle` 只覆盖单测级适配器断言（LS-5b 先例 `DataTypeLeafAdapterOracleTest.java:49-61`），不构成 M3 出口。
- 形态：复制 M0 的临时工程链（`run-ls5c-rawtable-pair.ps1:84-95` 复制源工程 → 构造脚本无 `-readOnly` 写入 → 取保存后最新 `.gbf`），双腿各建一次同构负载：java 腿开关关、native 腿开关开；负载须含 `Function Definitions`→`Function Parameters` 父子与 `Call Conv ID` 回指（§5 判据 1）。构造脚本按 `MakeCallingConventionCorpus.java` 的形态新写（如 `MakeSignatureCorpus.java`），其源哈希进 manifest。
- 落点/命名：`docs/programdb/evidence/ls5c-signature/2026MMDD-<tag>/<leg>/`，`<tag>`=`npp|shell32`，`<leg>`=`java|native`；每腿 `verify.txt`、`rawtable-oracle.txt`、`report.md`；工作副本落 `build/ls5c-signature/<tag>/project/`（build 下，不入库）。沿用 `evidence/ls5c-prereq/20261214-rawtable/{npp,shell32}/` 与 `evidence/ls5b-leaf-digest/20261214-m3/legA-<corpus>/` 的目录形态。
- 留档要求（按 `evidence/README.md:9-18`）：只提交判据产物与溯源；`.gbf`/`project/`/`corpus/` 是可再生捕获，已被 `.gitignore:97-113` 忽略，不入库。`verify.txt` 必须带 provenance 头（tag/source-project/database/db-sha256/db-bytes/corpus/tables/dbdump/command/oracle kept+dropped/exit），由既有脚本 `run-ls5c-rawtable-pair.ps1:146-171` 生成。另提交 `store-manifest.json`（每腿库文件名、bytes、FNV-1a64、SHA256、三表行数、corpus key/name 映射）与 `source-hashes.json`（脚本/Java/Rust 源哈希）以及 `*.log.cmd`（命令行）；`report.md` 写结论（PASS/FAIL + 差异）。
- 基线：锚点以 `M1` 动工前复跑为准，`84238e0d` 口径见 §5 第 5 条；M1 出口的非退化对比必须与该口径一致（历史 run `50337185678` 读数已作废）。

### 7.2 `M2` 产品接线四项裁定（2026-12-19，用户裁定 A2/B1/C1/D1，基线 `405eeb23`）

1. **A2：签名开关不改变长键两表的存储路径。** `Function Definitions` / `Function Parameters` 已由全局
   `ghidra.db.nativeTable.*` 开关覆盖，签名开关只做分类，不做 A1（开关关时强制回 Java B+ 树，与「关闭时行为与现状
   完全一致」冲突），也不做 A3（新增内核 body 编解码会扩 ABI 面）。**措辞校正**：这两表由内核拥有的是
   **内核行写**（native table put），body 仍由 Java `DBRecordCodec` 编码；不得写成「native 编码」。
2. **B1：`Calling Conventions` 走 `db.Table` 内部写缝。** 新增
   `Table.putRecordNativeFieldKey(DBRecord)`：内部完成 `DBRecordCodec` 编 body、`NativeFieldKeyTable.put`、
   root 与 recordCount 回写，全部在 `DBHandle` 锁内；adapter 只做开关判断与 Java 回退。不做整表 `TableStorage`
   下沉（B3）。CC append-only（§7.1.2），本阶段只接 put，不接 delete/update。
3. **C1：只补 recordCount。** 与 Java `putFieldKeyRecord` 等价（插入 +1、替换不变）；`maxKey` 不记，
   登记为既有语义差异（Java field-key 路径本身不跟踪 maxKey）。
4. **D1：活性自证用计数。** CC 计 `NativeFieldKeyTable.puts()`（经 `Table.nativeFieldKeyWriterPutsForTest()`），
   长键两表计 `NativeTableStorage.rowWrites()`；表述为「内核行写生效」，不声称内核 body 编码。

## 8 侦察（M0 已完成，登记备查）

- reader 闸门：`fieldkey.rs:93/144`、`native_reader.rs:142/332/430`；非长键 dump 走 `rows_raw`。
- oracle 侧：`TableDigest.java`（长键）、`TableRawDigest.java`（次级索引复合键）、
  `TableRawRowDigest.java`（**本单新增**，主表原始键行）。
- 构造语料：`MakeCallingConventionCorpus.java`（**本单新增**）。
- 编排：`run-ls5c-rawtable-pair.ps1`（**本单新增**）。
