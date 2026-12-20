# `LS-5d`（Settings 片）`M0` 准入补齐 — 交付报告

- **单号/性质**：`LS-5d` `M0`，docs-only（不写产品代码、不建分支、不 push、不改开关默认）
- **基线**：`master` @ `a5998154edffdf3e1d6e6dd5b857da6ac0c8acd1`
- **日期**：2026-12-21
- **条目**：`DA-待定-ls5d`（自检：`decision-log*.md` 内最大正式号 `DA225`，首个可用 `DA226`；按 `STAGE-INDEX.md` §6.1 规则 1 用待定号，合入 master 时发号）
- **结论**：`M0` 文档面完成；六条准入判据中 **②③ 满足、⑥ 落字、④ 部分闭、①⑤ 未闭** ⇒ **`M1` 不开工、`LS-5d` 仍不立项**。与 DA215 一致：**翻默认仍不翻**，本片只回答「能不能开工」。

## 1 交付物

| 文件 | 性质 | 应用后行数 | 应用后 sha256 |
|---|---|---:|---|
| `docs/programdb/design/l2-slice-datatype-settings-design.md` | 改写（43 行桩 → 完整片设计） | 392 | `a7c504138b5eb8495244986ac66558d82584f55b49e6f0ae932b65efc9102df5` |
| `docs/programdb/rust-core-boundary-contract.md` | 追加 §10.9 草案（+97 行） | 966 | `474d5ee7fb4f9cee21645cb9df249e7120bc799ebbbaaae44683f1b5a1225113` |
| `docs/programdb/STAGE-INDEX.md` | `LS-5d` 行 + §2 `LS-5` 行括注 + §4.1 更新块（+5/−3） | 347 | `09e5bb37cec45028c06f149a882660e346f4109eb31b648f0bb7df10d2fe94be` |
| `docs/programdb/decision-log-da153-slices.md` | 追加 `DA-待定-ls5d` 条目（+84 行） | 2152 | `5c28563e674dcbd1444edd577d2725cfeb81817b6ce89076db28c0fa9f45497d` |
| `docs/programdb/decision-log.md` | 未发号条目 4 条 → 5 条（+1/−1） | 236 | `644a6bea03617656f05458c8aa1f01fe7ea4d42ca4715cf021392e9f9a2ea93b` |

- **patch**：`0001-docs-ls5d-m0-admission.patch`（669 行，5 文件，`+564/−32`）
- **patch sha256**：`7bd8ac0b3ac2fba7b26e75122975271f38cd536708ec237d3df3fb80e6570f3f`

## 2 补丁应用校验

| 检查 | 命令 | 结果 |
|---|---|---|
| 前向应用到干净基线 | `git archive <baseline>` 解包到 `/tmp/ls5d-base`，再 `git apply --check -v <patch>` | **exit 0**（5 文件全部「正在检查补丁 …」通过） |
| 反向应用到当前工作树 | `git apply --check --reverse <patch>` | **exit 0**（证明补丁与工作树逐字节一致） |

- 工作树只改上述 5 个 docs 文件；无产品代码、无测试、无 ABI、无 `.gbf`、无开关默认改动。
- 未建分支、未 push；未触碰 `LS-6`/`LS-7`/`LS-8` 台账与历史 DA 正文。

## 3 本单核实到的四表实际构成（源码 + 两语料双向）

| 表 | `ver` | 键型 | 列编码 | `-noanalysis` 行数 npp/shell32 | 全分析 npp | 索引兄弟 |
|---|---:|---|---|---:|---:|---|
| `Default Settings` | 1 | `0x03` `LongField`（`SettingsID`） | `3,1,3,4` | 0 / 0（`root=-1`） | 2 | 有 `#0`（`0x33`） |
| `Default Settings Names` | 1 | `0x03` `LongField`（`NameIndex`） | `4` | 0 / 0 | 1 | **无** |
| `Instance Settings` | 1 | `0x03` `LongField`（`SettingsID`） | `3,1,3,4` | 0 / 0 | 4193 | 有 `#0`（`0x33`） |
| `Instance Settings Names` | 1 | `0x03` `LongField`（`NameIndex`） | `4` | 0 / 0 | 1 | **无** |

关键点（本片新钉，写入片设计 §1 与契约 §10.9）：

1. **索引兄弟只属两张主表**：主表 `createTable(name, V1_SETTINGS_SCHEMA, new int[]{0})`（`SettingsDBAdapterV1.java:66-69`）；
   名表 `createTable(name, V1_NAME_TABLE_SCHEMA)` 不带索引数组（`:70-71`）。语料侧两张名表后确无 `key=51` 条目。
   本片 **4 主 + 2 索引兄弟 = 6 条物理条目**。
2. **键语义两条**：**K1** 主表键 = `Table.getKey()`（`maxKey+1`，空表 0；`:99`、`db/Table.java:1049-1074`）；
   **K2** 名索引 = `Math.max(1, Table.getKey())` 且 `(short)` 截断、`1..32766`、名表行**只增不删**（`:195`、`:196-199`、`:122-140`）。
3. **`AssociationID` 三源混合**：`datatype_id`（`DataTypeSettingsDB.java:196-209`）、**组件行键**
   （`DataTypeComponentDB.java:529/538/547/554`，同一张 `Default Settings`）、地址长键（`ProgramBasedDataTypeManagerDB.java:292`、`:329-331`）。
4. **0 行是空 BTree 不是缺表**：四表在 `initializeAdapters`（`DataTypeManagerDB.java:310-422`，Settings 在 `:382`）即建，写入惰性。
5. **现有证据的口径边界**：`-noanalysis` 两语料 0 行；全分析 62 表 / 57 `engine=native` 中四表 `2/1/4193/1`
   （`evidence/l1-tables/20261208-0148-table-report-analysis/headless.log:278-279,290-291`）——只证「缝已覆盖」，
   全分析不可判（DA27 §4、DA90），**不得当行等价判据**。

## 4 准入六条逐条自评

| # | 判据 | 判定 | 未闭内容 / 依据 |
|---|---|---|---|
| ① | 存储侧先就位 + 差分证据 | **未闭** | 四表 `reader=ok`、全分析已 `engine=native`，但**无 `LS-5d` 立目逐表 digest 差分对**；两张 `#0` 只有 LS-4 `M1` 前 `unsupported` 快照 |
| ② | `L1′` 删除前提 | 满足 | DA85；独立开关可回退、不改 `.gbf` |
| ③ | 门禁有结论 | 满足 | DA65 PASS；锚点以 `M1` 动工前复跑为准（DA220：DB `641/0/0/30`、SM `1196/0/0/3`） |
| ④ | 片内三类清单 | **部分闭** | 三类清单已落片设计 §1.3–§1.5；契约 §10.9 仍是草案，`M1` 前定稿 |
| ⑤ | 大语料判据 | **未闭** | **四表两语料 `-noanalysis` 全 0 行** ⇒ 行等价只能由构造负载背；无 digest 对；**shell32 语料版本/sha 未 pin** |
| ⑥ | 回滚与停车条件 | 满足（本单落字） | 片设计 §5.3（10 条停车）/§5.4（回退自证） |

**明确未闭的两项（按要求点名）**：**语料 pin**（npp 沿用 v8.9.8.1 / 8,546,288 B / `c52c9ed2…b3cf`；
shell32 仅知 `bytes=8306176`，版本与 sha256 未 pin）与 **digest 对**（四表未建 `LS-5d` 立目差分对；两张 `#0` 未复跑）。
⇒ `M1` 不具备开工条件。

## 5 开关建议（未落代码）

- 建议名：`ghidra.db.nativeSettingsRowCodec.enabled`，**默认 `false`**。
- 命名理由（片设计 §6）：① 覆盖「Settings 表族」（含地址键的 `Instance Settings`），带 `DataType` 会把实例设置读成越界；
  ② `DataType` 前缀已被 a/b/c 三开关占用，本片独立取号、独立回退，不应读成第四个子开关；
  ③ 与 `nativeFunctionRowCodec`/`nativeRelocationRowCodec` 的 `<domain>RowCodec` 构词一致；
  ④ 范围声明交给**精确 schema 分类器**，不靠名字前缀推断。
- 语义：域分类/取证门，不是第二存储路径选择器；单独开零行为变化，真正走内核仍要全局三开关同调
  （`NativeTableStorage.java:516-519`）。分类器只按 schema：两张主表同形 → 同一 kind；两张名表同形 → 同一 kind，
  **不按表名区分 Default/Instance**。
- 本单**不落骨架/单测**；翻默认另立单（DA215）。

## 6 与 DA215 的关系

DA215 裁「本轮不翻默认」。本单只做准入：不动 `nativeTable`/`nativeBufferMgr`/`nativeManaged` 与
`nativeDataTypeRowCodec`/`nativeDataTypeLeafRowCodec`/`nativeDataTypeSignatureRowCodec`/`nativeL2IndexRow` 的任何默认值，
也不改事件产生位置。片设计 §5.3 第 9 条与契约 §10.9 停车条件第 10 条把「要求翻默认或改事件位置」写成停车条件。

## 7 复现命令

```bash
# 基线
git rev-parse HEAD            # a5998154edffdf3e1d6e6dd5b857da6ac0c8acd1
git status --porcelain        # 仅 5 个 docs 文件 M

# 前向校验（干净基线，不污染工作树）
rm -rf /tmp/ls5d-base && mkdir -p /tmp/ls5d-base
git archive a5998154edffdf3e1d6e6dd5b857da6ac0c8acd1 | tar -x -C /tmp/ls5d-base
cd /tmp/ls5d-base && git apply --check -v <patch>     # exit 0

# 反向校验（当前工作树）
git apply --check --reverse <patch>                    # exit 0

# 文件哈希/行数
sha256sum docs/programdb/design/l2-slice-datatype-settings-design.md \
          docs/programdb/rust-core-boundary-contract.md \
          docs/programdb/STAGE-INDEX.md \
          docs/programdb/decision-log-da153-slices.md \
          docs/programdb/decision-log.md
```

## 8 遗留（`M1` 前必须关）

1. shell32 语料 pin（版本 + sha256；`A12` 未就绪则记「未闭」）。
2. 四表 `LS-5d` 立目逐表 digest 差分对（`-noanalysis` 两语料；0 行时只能写「空形状 + `count=0`」）。
3. 两张 `#0` 在 LS-4 `M1` 之后复跑 `rows`/键摘要（`TableRawDigest.java -StoredKeys` vs `dbdump --verify`）。
4. 构造负载口径落字（片设计 §4.3 的七项形状）与 `DBHandle.saveAs` 双腿产物。
5. 开关骨架与单测（后续实施单）。
6. `LS-5d` 立项与正式发号（首个可用 `DA226`）。
