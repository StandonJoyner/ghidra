# LS-7 M2 `error -4` 归因（只读取证）

> **只读**：未改产品代码、未改判据、未建 PR；未运行任何构建或负载。
> 基线 `master` `2053cc254e75db845c65707a5d0f3ad32f416129`（本地 HEAD 同一 commit，所在分支 `trae/agent-3ccb896f9b71f7b7`）。
> 证据来源：run `51121090426` / job `157866603215` 的上传产物 `ls7-m2-evidence.zip`（解包到 `/tmp/ls7-art`），
> 以及同 commit 源码。下文行号均按该 commit。

---

## 0 结论摘要

| # | 问题 | 判定 | 一句话依据 |
|---|---|---|---|
| 1 | `error -4` 是什么 | **`GN_E_ILLEGAL_ARG`（-4）**，但触发条件是**内核未实现的引擎分支**，不是入参/状态非法；只有 `gn_last_error()` 文案能区分 | `include/ghidra_native_db.h:79`（`#define GN_E_ILLEGAL_ARG (-4)`）、`src/lib.rs:74`；`engine.rs:2100-2101` 用 `illegal("field-key leaf removal pending")` 产生该码，`engine.rs:2052-2054` 注释自述「need parent entry removal (deleteEntry) -- next batch」 |
| 2 | 能力缺口还是调用方用错 | **能力缺口**。调用方（Java 索引维护）没有用错；LS-7 是第一个把索引后备树**删到空**的片（B6 删 1701 条、B7 `deleteAll` 1700 条），LS-6/LS-8 从未走到该分支。`columns=0` **不是**原因 | guard 只看「叶剩余键数==0 且 path 非空」（`engine.rs:2097-2101`），与列数/键型无关；同一拒绝在变长键测试里也被断言（`tests.rs:5907-5918`） |
| 3 | 若属未实现：规模量级 | **只动 native B+tree 字段键引擎一层**（`fieldnode.rs` + `engine.rs`），**不触 ABI、不改 Java**；有完整参照实现（Java `FixedKeyInteriorNode.deleteChild`、Rust 长键引擎已移植版）；量级为新增数个内部原语 + 数百行 + 改一条现有红测 | 见 §4 |
| 附 1 | `unsupportedIterators=1` | **两语料 native 腿 stage-B 均为 1**（java 腿 0），与 DA230 基线 1 相同，不因本片增加；该计数只在读路径 refusal 处递增，维护删除不碰它 | `wiring-counts.txt:6`（两腿）；`decision-log.md:216`、`decision-log-da153-slices.md:2533/2751`；`FieldIndexTable.java:451/490/495/783/898` |
| 附 2 | 4 条告警是否重复计数 | **不是**。4 条 = 4 次独立行删除各自被拒；两个表各 2 条是两棵 3 叶树各删空两个非根叶，不是同一次删除记两次 | `write.log:56-59`；`Table.java:664-672`、`1868-1876`、`1903-1909`；失败键缺失时返回 `Ok(false)` 不产生第二条 -4（`engine.rs:2158-2161`） |

---

## 1 证据清单（可复核）

| 证据 | 位置 | 内容 |
|---|---|---|
| run 元数据 | `gh run view 51121090426 --repo StandonJoyner/ghidra` | conclusion=failure；job `ls7-m2-references-writepair-real-db`；仅 step 13 失败 |
| 失败判定 | 日志 `LS7-M2-TOOLS: FAIL native leg: fallbackWarnings is not 0`（npp/node 各一条） | 判据在 runner，不在 stage 负载 |
| 计数 | `.../20261222-m2/{npp,node}/native/wiring-counts.txt:6` | `stage-b: WIRING stage=B globals fallbackWarnings=4 unsupportedIterators=1` |
| 警告原文 | `.../{npp,node}/native/write.log:56-59` | 4 行，全部 `WARN native index maintenance unavailable for FromBigRefList_<hex>: gn_table_delete_fieldkey failed: error -4: field-key leaf removal pending (FieldIndexTable)`；npp/node 逐字相同，仅环境行不同 |
| 两表身份 | `.../npp/native/stage-a-manifest.txt:8-9,13-14` | `…_2000000331000020` 1700 行、`…_2000000331000030` 1701 行；索引兄弟 `#0` 均 `columns=0`、`entries==rows`、`paired=1` |
| 触发步骤 | `.../{npp,node}/native/stage-b-manifest.txt:8-11` | B5 删 1（表仍 1700 行）；B6 删 1701 到空；B7 `removeAllReferencesFrom` 删 1700 |
| 对照腿 | `.../{npp,node}/java/wiring-counts.txt:6` | `fallbackWarnings=0 unsupportedIterators=0`（java 腿结构性 0） |

`gh` 取回的命令（记录用）：

```
gh api repos/StandonJoyner/ghidra/actions/jobs/157866603215/logs   # 文本日志
gh run download 51121090426 --repo StandonJoyner/ghidra -D /tmp/ls7-art  # 证据 zip
```

> 说明：`write.log` 里 4 条 WARN 与 `fallbackWarnings=4` 一一对应。`recordFallback()` 在 Java 侧有 5 个调用点
> （`FieldIndexTable.java:206/340/518/807/917`），但只有 `:339-345` 的 catch 打印 "native index maintenance unavailable"，
> 其余分别打印 point query / index rows / primary keys 文案。日志中这两类文案为 0 条，故 4 个计数全部来自维护删除。

---

## 2 Q1：`error -4` 的常量与整条返回路径

### 2.1 常量

- `native/ghidra-native/include/ghidra_native_db.h:79`：`#define GN_E_ILLEGAL_ARG (-4)`（文件头 `:9` 的错误码总表同）。
- `native/ghidra-native/src/lib.rs:74`：`pub(crate) const GN_E_ILLEGAL_ARG: i32 = -4;`
- Java 侧不解释码值，只把 `rc` 和 `gn_last_error()` 拼成文案：`NativeFieldKeyTable.java:407-409`
  → `error <rc>: <lastError>`，即日志里的 `error -4: field-key leaf removal pending`。

### 2.2 链路（导出 → 实现）

| 层 | 位置 | 关键行为 |
|---|---|---|
| C 头导出 | `include/ghidra_native_db.h:1068-1071` | `GN_API int32_t gn_table_delete_fieldkey(gn_handle, const uint8_t*, int32_t, int32_t*, uint8_t*)` |
| 头注释 | `include/ghidra_native_db.h:1061-1064` | **已陈旧**：仍写「root is a single leaf … splits, updates and chained bodies refuse」，而 split/update 早已落地（见 §4.4） |
| FFI 层 | `src/db/ffi_table.rs:937-976` | `require_out` 945-952；长度/空指针检查 960-961；键切片 964；`table::delete_fieldkey_body` 965；成功写 `out_root/out_deleted` 966-971；失败**原样透传** 973 |
| 分发 | `src/db/table.rs:1195-1199` | 非 test 构建 `pub(crate) use crate::db::btree::engine::*;`；`:599` 的 flat stub 只在 `cfg(test)`/`test-table-engine` 下生效 |
| engine 入口 | `src/db/btree/engine.rs:1084-1086` | `delete_fieldkey_body(table,key)` → `fieldkey_write(table,key,None)` |
| engine 事务壳 | `engine.rs:1288-1322` | 取表/校验 bm/usage；`outcome` 成功才发事件（1294-1320），失败不记事件 |
| 形状判定 | `engine.rs:1329-1374` | 索引后备表 `fixed_length=Some(0)` → `FkMode::Fixed{key_size,record_length:0}`（1359-1371） |
| 下降 | `engine.rs:1502-1542` | 沿途 `path.push((父id,子索引))`；`path` 为空 ⇔ 落点是根叶 |
| 删除分支 | `engine.rs:2052-2163` | 2052-2054 注释：删除仅「单叶范围」，删空非根叶需要父项删除，留待下一批 |
| **拒绝点** | `engine.rs:2097-2101` | `remaining = FieldLeaf::key_count()`；`if remaining == 0 && !path.is_empty() { abort_err!(illegal("field-key leaf removal pending")); }` |
| 错误构造 | `engine.rs:1068-1071` | `illegal(msg)` → `set_err(msg, GN_E_ILLEGAL_ARG)` 并返回 -4 |
| 回滚 | `engine.rs:1449-1454` | `abort_err!` 先 `txn.abort()` 再 `Err(code)`；被拒删除不改树（测试 `tests.rs:5907-5918` 断言） |
| 缺失键对照 | `engine.rs:2158-2161` | `W::NotFound` → `Ok((engine.root,false))`：**键不存在不是错误**，这正是「重复删除不会产生第二条 -4」的依据 |

### 2.3 回答

`-4` 在 ABI 上是 `GN_E_ILLEGAL_ARG`，但本例中 FFI 的三个入参检查（`ffi_table.rs:960-961`：`key_len>0`、`key` 非空）
全部通过，键也真实存在于树中；被拒发生在引擎内部的**状态/形状**判断后，是「父项删除（deleteEntry）尚未实现」。
所以它本质是**能力缺口**，只是借用了 `GN_E_ILLEGAL_ARG` 这个通用「参数非法」码，调用方若不读 `gn_last_error()`
文本，无法把它与真正的入参错误区分开。`engine.rs:2052-2054` 的注释是这一判断的直接自述。

---

## 3 Q2：能力缺口，不是调用方用错

### 3.1 调用方没有用错（调用面全是产品自己的路径）

- `FieldIndexTable.deleteEntry(record)`（`FieldIndexTable.java:287-298`）由 `Table.deletedRecord` 调用
  （`Table.java:664-672`，每个被删记录、每个被索引列各一次），后者来自
  `Table.deleteNativeRecord`（`Table.java:1868-1876`，索引回调在删主行之前）与
  `Table.deleteNativeAll`（`Table.java:1903-1909`，按键升序**逐条**删）。
- `deleteEntry` 把整条键交给内核（`tryNativeMaintain(f,false)`，`:294`），失败才走 Java 后备写（`:297`）。
  整个过程没有非法键、没有空指针、没有越界参数。

### 3.2 触发条件只有一条：删掉「非根叶的最后一个键」

- `engine.rs:2097-2101`：删除成功后重算该叶键数，`remaining==0 && !path.is_empty()` 才拒绝。
- 单测已经把这条语义钉死：`tests.rs` 先把每个叶删到「只剩 1 键」（`"only one key per leaf may remain"`），
  再删 `survivors[0]`，断言返回 `GN_E_ILLEGAL_ARG` 且文案含 `leaf removal pending`、树保持原样（`tests.rs:5907-5918`）。
- 根叶删空则允许：`engine.rs:2103-2110` 提交后 `engine.root=-1; Ok((-1,true))`。

### 3.3 为什么 LS-6/LS-8 从未触发、LS-7 触发

- LS-7 的 B6 是「1701 条逐条删到空」、B7 是 `removeAllReferencesFrom` → `deleteAll`（1700 条）；
  两者都会把索引树从多叶删到只剩根叶（`stage-b-manifest.txt:9,11`）。
- LS-6（Functions）与 LS-8（Relocation）的写负载没有「把整棵索引树删空」的步骤，删除只发生在树仍有非根叶、
  且每次删的都不是某叶的最后一个键，所以 `remaining==0 && !path.is_empty()` 从未成立。它们的
  `fallbackWarnings=0` 是「路径没被走到」，不是「路径可用」——与 LS-7 M1 已记录的口径同理
  （`decision-log-da153-slices.md:2751`：native 腿 `servedRows=0` 时 `fallbackWarnings=0` 只记不作证据）。
- 形状排除：`columns=0`（索引后备表零数据列）只决定 `record_length=0`，从而决定条目跨度 16B
  （`ffi_table.rs:106-165` 的 `parse_schema`：空字段列表 → `Some(0)`；单测 `ffi_table.rs:2308-2318`；
  引擎据此走 `FkMode::Fixed`，`engine.rs:1359-1371`）。guard 不读列数、不读键型，只读叶键数与 path 深度。
  同一拒绝在**变长字符串键**形状下也有红测（`tests.rs:5907-5918` 用 `VAR_SHAPE`），可见与零列无关。

### 3.4 为什么每表恰好 2 条（同形、同序）

按同 commit 常量可复算（这是**推算**，日志不含键，无法直接指认具体行）：

- 页大小：`DEFAULT_BUFFER_SIZE=16*1024`（`bmgr.rs:40`），`get_recommended_buffer_size` 扣 5 字节前缀
  （`bmgr.rs:70-79`）→ 结点镜像约 16379B；类型 7（定长键/定长记录）叶：头条 13B、条目跨度
  `key_size+record_length = 16+0`（`fieldnode.rs:113-123,1510`）→ 单叶约 1022 键；分裂点 `count/2`
  （`fieldnode.rs:1601-1623`）。
- 1701 个升序键（payload 按 `to = range + i*STEP` 递增追加，`ReferencesWritePayload.java:588-597`）→
  叶分布约 511 / 511 / 679，共 **3 叶**。
- 升序逐条删（`Table.java:1903-1909` 收集键后升序删）→ 第 1 叶删空即第 1 条告警；Java 后备删除把空叶
  从父项摘除（`FixedKeyRecordNode.removeLeaf` → `FixedKeyInteriorNode.deleteChild`），父项仍余 2 子；
  第 2 叶删空即第 2 条告警，此时父项只剩 2 子且是根 → 根塌缩为单叶（`FixedKeyInteriorNode.java:433-463`）；
  余下 679 条全部落在根叶上，**允许**，不再告警。
- 表 `…0020`：B4 后 1701 键、B5 删掉 `inBig[0]`（`getReferencesFrom` 按 Address 索引序的第一条）→ 1700 键、仍 3 叶；B7 从头删空，同样只在前两叶
  删空时各告警一次 → 2 条。
- 与实测一致：`write.log:56-59` 顺序是 `…0030 ×2` 然后 `…0020 ×2`（B5 在前、却无 `…0020` 行，说明 B5
  没删空任何叶；B6 在前、B7 在后，顺序吻合）。
- 结论：2 条 = 2 个不同行键的删除各自被拒，**不是同一次删除计两次**；同理 4 条 = 4 个不同行。

---

## 4 Q3：若确属未实现——规模量级（不写方案）

### 4.1 要动哪一层

| 层 | 是否需要动 | 依据 |
|---|---|---|
| C ABI / 导出签名 | **否** | `gn_table_delete_fieldkey` 入参与 `out_root/out_deleted` 语义不变（`ffi_table.rs:937-976`）；成功路径本就回传新 root |
| Java 索引层 | **否** | `FieldIndexTable.java:320-335` 已接受新 root 并调 `updateRootBufferIdFromNative`/`noteNativeWrite`/`adjustRecordCountFromNative` |
| native 引擎（字段键 B+tree） | **是** | `engine.rs:2097-2163` 删除分支；`fieldnode.rs` 内部结点原语 |

### 4.2 缺的具体部件

- `fieldnode.rs`：目前只有内部结点**插入/改键**（变长 `insert_var_interior_entry:1358`、`update_var_interior_key:1388`；
  定长 `insert_fixed_interior_entry:1643`），**没有**内部结点删项、左右搬移/合并（`grep` 无对应函数）。
- `engine.rs`：删除分支缺「摘除空叶 → 删父项 → 递归修正分隔键 → 二子根塌缩」；现有 2111-2150 只处理
  「叶非空但首键变化」的向上改键，可部分复用。
- 事务簿记：`FieldkeyTxn` 只有 `created`/`chains`（`engine.rs:1093-1103`），`commit` 只释放 dirty/loaded
  （`engine.rs:1204-1231`），**没有**「已删 buffer」列表；需要新增一条（底层 `Bm::delete_buffer` 已存在：
  `bmgr.rs:2320`；长键引擎用的 `OpJournal::delete_buffer` 在 `node.rs:1144`）。

### 4.3 可参照的现成实现

1. **语义参照（权威）**：Java `FixedKeyRecordNode.removeLeaf`（含 prev/next 链接修正）与
   `FixedKeyInteriorNode.deleteChild`/`balanceChild`（`FixedKeyInteriorNode.java:433-530`）；
   变长内部结点可参照 `VarKeyInteriorNode.deleteEntry`（同目录）。
2. **Rust 已移植参照**：长键引擎 `engine.rs:2607-2650`（`delete_child`，含二子根塌缩）与
   `engine.rs:2652-2715`（`balance_child`），底层 `interior.rs:101 delete_entry`。差别在键形态：
   长键是定宽 8B 整数索引，字段键内部结点是变长/16B 定宽（`FieldInterior`，`fieldnode.rs:1814+`），
   删除/搬移需按各自布局实现，不能直接套用。

### 4.4 量级与风险

- 文件：2 个（`fieldnode.rs`、`engine.rs`）；新增约 3–6 个内部原语（内部删项、搬移/合并、根塌缩、事务删 buffer），
  改造 1 个删除分支；**数百行**级别，无新导出、无 ABI bump、无 Java 改动。
- 现有红测必须改：`tests.rs:5907-5918` 目前把「拒绝」当正确行为断言（含文案与树不变），实现后要改成
  成功断言，并补多叶删除/合并/树高收缩/叶链 prev-next 完整性用例。
- 主要风险不在规模，在 O1：删叶会释放 buffer、改 root，字节级与 Java 的 `removeLeaf`/`deleteChild` 顺序
  必须逐字节对齐（G7 设计已把「删空非根叶」登记为 O1 差异点，`g7-fieldkey-write-design.md:102`；
  该文引用的 `engine.rs:1636-1638` 行号已漂移到现行 `2100-2101`）。

---

## 5 附带两问

### 5.1 `unsupportedIterators=1` 没有因本片增加

- 两语料 native 腿 stage-B 均为 `1`（`.../{npp,node}/native/wiring-counts.txt:6`），java 腿为 `0`
  （`.../java/wiring-counts.txt:6`）。
- DA230 基线同为 `1`（`decision-log.md:216`；`decision-log-da153-slices.md:2533`「明确拒绝记账、不并入 fallbackWarnings」、
  `:2751`「与 DA230 基线 1 相同、不因本片增加」）。
- 机制上本片也不可能抬高它：`recordUnsupported` 只在读路径的 refusal 处调用
  （`FieldIndexTable.java:451/490/495/783/898`），`tryNativeMaintain` 的删除路径只调 `recordFallback`
  （`:340`）与 `recordMaintenanceWrite`（`:336`）。

### 5.2 四条告警不是重复计数

- 每条 WARN 来自 `tryNativeMaintain` 的 catch（`FieldIndexTable.java:339-345`），每次调用最多一条；
  一次 `Table.deletedRecord` 对每个索引列只调一次 `deleteEntry`（`Table.java:664-672`）。
- 被拒后同一条键立刻由 Java 后备删除（`FieldIndexTable.java:297`）；若之后再对同一键发起 downcall，
  内核走 `W::NotFound → Ok((root,false))`（`engine.rs:2158-2161`），**不会再产生 -4**。因此不存在
  「同一次删除被记两次」的路径。
- 因此：`…0030` 两条 = 两个不同行键在 B6 中被拒；`…0020` 两条 = 两个不同行键在 B7 中被拒；共 4 个不同行。
- 顺序佐证：`write.log:56-59` 为 `…0030, …0030, …0020, …0020`；B5 在 B6 之前且操作 `…0020`，若 B5 触发
  必然先出现 `…0020` 行——实测没有，故 B5 未触发。

---

## 6 查不到 / 边界（不用推断冒充结论）

1. **具体被拒行键查不到**：告警文案只带表名与错误文本，不带键；`stage-b-manifest` 的计数是按步骤聚合，
   没有逐键路由记录。§3.4 的「前两叶各一次」是按代码常量与 Java 塌缩规则**推算**，与实测的 2+2 和
   日志顺序一致，但不等同于直接观测到具体键。
2. **未重跑负载**：本环境没有 JDK 25 发行版与 native 产物，未重建证据；以上全部基于 run `51121090426`
   的 artifact 与同 commit 源码。`write.log` 证据只存在于该 artifact（未入仓）。
3. **两处文档漂移（只登记、不改）**：
   - `include/ghidra_native_db.h:1061-1064` 仍把 `gn_table_*_fieldkey` 描述为「单叶、split/update 拒绝」，
     与现实现（split/update 已落地，`engine.rs:1763-1801`、`:1745-1762`）不符；
   - `g7-fieldkey-write-design.md:102` 引用的 `engine.rs:1636-1638` 已漂移到 `engine.rs:2100-2101`。
4. **stage 自身判 PASS 不矛盾**：`stage-b-manifest.txt` 末尾写 `RESULT: PASS stage=B`，因为该文件只判阶段内
   计数；`fallbackWarnings` 的门在 runner（`run-ls7-references-writepair.sh:877-878`，仅 native 腿），
   失败结论由 runner 给出，与日志一致。
