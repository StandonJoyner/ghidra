# 决策日志分片：DA153 起（`LS-1` 内存片与后续 T1 补片）

本分片自 `DA176` 起（`DA153`–`DA175` 仍留在前一分片 `decision-log-da120-152-slices.md` 尾部，未迁移）。
编号规则与索引见 `decision-log.md`；只追加 `## DAxxx <标题>（YYYY-MM-DD）` 标题。

---

## DA176 T1 补片三项裁决：mapped 入首版、A17/A18/A19 终态登记、A13 壳侧尾巴独立小片（2026-12-14）

**日期**：2026-12-14　**分支**：`master`　**状态**：owner 裁决已落字；本单不改代码、不改任何开关默认、不改 `.gbf` 布局、不排期。

### 一、背景

`LS-1` 内存域盘点（`inventory/2026-12-14-ls1-memory.md`）给出 8 条发行阻塞与 §3 三项待裁决：A11 mapped 子块是否进 T1 首版；A17/A18/A19 三项「按收益停车」与约束 5 的冲突；A13 记录号分配与删除不回收的跨域先后。owner 于 2026-12-14 逐项裁决，并指示「按顺序推进，直到完成 LS-1 内存片」。

### 二、决定

1. **A11 进 T1 首版，改判「T1 必迁」**（两步）：
   - **现在（便宜）**：壳侧对 mapped 的创建/读写**显式失败**，不留 Java 语义；把「语料 mapped=0」固化成**回归闸门**（现已有实测脚本可用）；债务登记。
   - **T1 收口前**：下沉 `ByteMappingScheme` 比例编码 + 地址重入 + bit-mapped 逐位路径；判据用现成 `ByteMappedMemoryBlockTest`（`test.slow`）+ 构造语料对拍；需扩 ABI；依赖 A03 与 A05。
2. **A17/A18/A19 逐条填进 §9.2「终态归属登记」**（约束 5 自己的要求，原先该登记面是空的）：
   - **A17**：不是约束 5 冲突，且证据错配（DA117 的 40.3% 实为 `BufferFile::write_all` 载荷写入去重命中率、不是内存镜像收益）⇒ **拆条**、**不登记 §9.2**、**不阻塞**。
   - **A18**：真冲突，两条停车理由都不成立；**不能登记「终态留 Java」**⇒ 判「T1 必迁」或「产品内显式失败」，本单选**产品内显式失败**：产品内 `DBHandle.rebuild` 与 `Table.rebuild` 抛 `UnsupportedOperationException`（不降级到 Java 引擎）；`ConsistencyCheck` 脚本的 `isConsistent` 仍走内核 `gn_table_is_consistent`，不一致时报告「本构建不支持 rebuild」并停止、不提供 rebuild 分支；Java 引擎的 rebuild 只保留在测试树 oracle。
   - **A19**：能力已在 Rust，缺的是点查 ABI + 接线、归属错位 ⇒ **移出 LS-1 计数、归 `UC-C2`**；残余与 G7 同片收口。
3. **A13**：按「前两个子语义先解除、第三个挂 G2/G3」处理——壳侧 `bind_master`/`alloc_key` 接线 + master 第 7 列（`maxKey`）双写定序立成**独立小片**（G1 的壳侧尾巴）；判据 = G1 已有 FFI 用例 + 一条 Java 端到端用例（bind → alloc → 写 → 存盘 → 重开 → 再 bind 读到同一 maxKey，且 master 行体长度不变）；同时订正 `design/uc-c2-record-keys.md:3` 状态行与 §8 D1 行阻塞点表述。
4. **§9.2 增设「终态归属登记」类**（`design/t1-target-spec.md` §9.2），三项逐条填（见第 2 条），A17 拆条不入登记。

### 三、落点

1. `docs/programdb/design/t1-ls1-memory-spec.md` 新增（已采纳）：范围、单元 U0–U7、依赖、出口判据、三项裁决表、终态归属登记。
2. `docs/programdb/design/t1-target-spec.md` §9.2 增设「终态归属登记」类并填 A17/A18/A19。
3. `docs/programdb/design/uc-c2-record-keys.md:3` 状态行与 §8 D1 行阻塞点按第 3 条订正。
4. `docs/programdb/rust-core-boundary-contract.md` §10.6 新增 LS-1 条款。
5. `docs/programdb/inventory/2026-12-14-ls1-memory.md` §3 加裁决注记、§6 计数按裁决改为 9 条阻塞（A11 进门）、待裁决 0。
6. `docs/programdb/STAGE-INDEX.md` §5 ① 的「LS-1/LS-3 仍缺条款」注释按 §10.6 落盘后订正（LS-3 仍未写）。
7. 本条追加于新分片 `decision-log-da153-slices.md`；`decision-log.md` 全局索引增行。

### 四、理由

- A11：mapped 是内存语义的一部分，T1 不迁就留 Java 语义；「语料 mapped=0」只能证明不阻塞当下，不能替代迁移。先做显式失败与闸门，是不给壳留 Java 语义的便宜路径。
- A17：增量镜像与全量 `gn_mem_reload` 的语义等价（O1–O6 一致），属性能优化；原停车证据测的是 BufferFile 写入去重，不能支持「镜像增量收益」，且不构成约束 5 的冲突。
- A18：rebuild 是维护/修复路径，不在可观察集；产品内显式失败避免把「终态留 Java」写进登记，同时保持检查能力（`isConsistent` 已走内核）。
- A19：字段键写形态已由 G7 落进内核（DA174/175 收口），剩余缺口是点查 ABI + 接线，属 `UC-C2` 域。
- A13：分配与删除不复用已由 G1 的 ABI 落地，回滚复用 key 由 G2/G3 已关账；壳侧接线与顺序是独立小片，不阻塞 LS-1 其余单元。

### 五、未决

- 规格 §9.2 第 4–9 项仍未决；开关去留与翻默认另立单（DA172 连带待办）。
- `LS-1` 其余 53 条 `LS` 域阻塞项的顺序待本片收口后按盘点 §2.9 依赖链排。

### 六、不动的东西

- 不改代码、不改任何开关默认、不改 `.gbf` 字节布局、不排期；各 `LS` 域阻塞项不在本单（`LS-1` 9 条由 `t1-ls1-memory-spec.md` 承接）。

## DA177 T1 LS-1 实现批次技术裁定：ABI minor 2 与 -14/-15 分配、U2 signed 位、溢出判定、U6 现在一步与 mapped=0 闸门（2026-12-15）

### 一、背景

owner 于 2026-12-15 指示「建立目标，按顺序推进，直到完成 LS-1 内存片」。U0–U7 八个单元的设计文档已于 `2b4a40b9d7` 落盘；实现按 Rust 侧串行（U1→U2→U3→U4→U5→U7）、Java 侧（U0/U6）并行的节奏推进。实现中暴露若干设计稿未定的 ABI 细节，由 lead 在本单一次性裁定。

### 二、决定

1. **ABI 版本**：`GN_ABI_VERSION` 由 U1 一次性 `0x0001_0001` → `0x0001_0002`（`native/ghidra-native/src/lib.rs`）。此后所有单元只追加导出，不再 bump。依据：四个单元设计都提出 minor bump，取"一次只升一次"避免同轮重复改版本与消费者误判；Java 侧只校验 major（`(abi>>>16)`），minor 升级安全。
2. **新错误码只有两个**：`GN_MEM_BAD_ROW=-14`、`GN_MEM_BAD_SUB_KEY=-15`，归 U1 分配；U2/U3/U4/U5/U7 复用既有码（`-2/-4/-7/-9/-12/-100/-101`），不得再新增（需要时停下上报）。
3. **U2 `GnMemBlockDesc.flags` bit2 = `signed_space`**：调用方事实，内核只消费不派生；`space_id` 是不透明 u32、既有 mem ABI 无空间类型，无法派生符号。结构为本次新建、未发布，32 字节布局不变；bits3..31 仍 reserved=0。`gn_mem_find_block` 输出 `GnMemAddrBlock.signed_space` 回填该位。
4. **U2 溢出判定用 Java oracle 的「end = base + length − 1 必须可表示」**（不是 `base + length`）：有符号空间按 `i64` 检查 end，无符号空间按 `u64` 检查 end；因此 end 恰为 `i64::MAX`（或 `u64::MAX`）的块合法，与 `MemoryBlockDB.getBlock`/`GenericAddress` 的 end 语义一致。
5. **U6「现在」一步按 DA176 收口**：壳侧创建点抛 `UnsupportedOperationException("T1: mapped sub-blocks are not supported in the product runtime (A11/U6)")`（`MemoryMapDB` 两个 create 入口、`createBlock` 克隆路径、`MemoryMapDBAdapterV3` 兜底），`MemoryBlockDB` 读写抛 `MemoryAccessException("T1: mapped sub-block read|write is not served by the native memory runtime")`；新闸门脚本 `docs/programdb/tools/check-l1-mem-mapped-zero.ps1`（`-SelfTest` 负控 + 真实语料），基线输出 `mappedSubBlocks=0 blocks=8 observedSubTypes=2,4`；债务登记写入 `l2-slice-memory-design.md` §11.10 与 `t1-ls1-memory-spec.md` §1.3。**测试树 oracle 开关**：产品默认始终拒绝（`mappedOracleForTests=false`），仅在测试树用 `MemoryMapDB.setMappedOracleForTests(boolean)` 打开旧 Java 映射路径（`MemoryMapDB`/`MemoryMapDBAdapterV3`/`MemoryBlockDB` 守卫读同一静态位），Oracle 测试类（`MemBlockDBTest`、`ByteMappedMemoryBlockTest`、`BitMappedMemoryBlockTest`、`MemoryManagerTest`、`MemoryWriteCheckTest`、`AddBlockModelTest`、`MemoryMapProvider1Test`、`AddressKeyIteratorTest`、`AddressIndexPrimaryKeyIteratorTest`、`MemoryMapSarifTest`）在 `setUp/@Before` 打开、`tearDown/@After` 复位；`MemoryMapDBAdapterV3.createBlock` 在开关打开时恢复对 `createMappedBlock` 的旧委托。回归证据：`MemBlockDBTest` 37/37 绿（logs/u6-oracle-memblock-junit.xml）、`MappedBlockExplicitFailureTest` 4/4 绿（logs/u6-green-junit.xml）；构建用 `-x :ghidra-native:cargoBuild` 规避并行 Rust 单元未完成的编译失败（DLL 已有 ABI 0x10002）。

### 三、落点

1. `native/ghidra-native/src/lib.rs`（ABI minor 2）、`native/ghidra-native/include/ghidra_native_db.h` 尾部追加（U1/U2 区段）。
2. `docs/programdb/design/t1-ls1-u2-address-block-design.md` 头文件注释（bit2 语义以头文件为准）。
3. `docs/programdb/design/l2-slice-memory-design.md` §11.10 债务表新增 `A11/U6 mapped 子块` 行；`docs/programdb/design/t1-ls1-memory-spec.md` §1.3 终态归属登记新增 A11 行。
4. `docs/programdb/tools/check-l1-mem-mapped-zero.ps1` 新增。
5. 单元证据：`docs/programdb/evidence/rust-core/u0..u7/CONTRACT.md`。

### 四、理由

- 版本与错误码若每单元各占一份，消费者无法判断哪一版起有哪些符号；一次性分配加 append-only 铁律，比逐单元 bump 更可验证。
- `signed_space` 属「文件/调用方事实」，不是内核可推导量；放进 flags 未用位比新增一个 4 字节字段（打破 32B 布局）便宜，且结构未发布。
- end-based 判定是 Java oracle 的原语义；`base + length` 判定会把 end==max 的合法块误拒，属 O2 偏差。
- U6 现在一步是 DA176 明文「不留 Java 语义」的最便宜落地；闸门只锁现状（mapped=0），不宣称映射正确。

### 五、未决

- U6「T1 收口前」一步（`GnMemMappedSub`、`-20..-23` 错误码、`gn_mem_mapped_*`）仍待排期。
- U3/U4/U5/U7 的 ABI 追加在实现中若出现设计稿外的新错误码或版本需求，另立裁决。

### 六、不动的东西

- 不改 `.gbf` 字节布局、不翻开关默认、不排期；已发布的既有导出与结构体逐字节不变。

## DA178 T1 LS-1 内存片实现批次收口：U0–U7 全部落地，残余债务七项登记（2026-12-15）

### 一、结论

`t1-ls1-memory-spec.md`（DA176）定的 8 个单元 `U0`–`U7` 已**全部落地**，9 条发行阻塞 `A02/A03/A06/A09/A11/A12/A13/A14/A15` 均有对应实现与证据；汇总记录 `docs/programdb/evidence/rust-core/ls1/CONTRACT.md`，各单元证据 `docs/programdb/evidence/rust-core/u0..u7/CONTRACT.md`。本次只收口实现批次并登记残余，不改 `.gbf` 布局、不翻任何开关默认、不把 Java 实现当产品能力。

### 二、组合复核（2026-12-15，lead 亲自运行，日志在 `evidence/rust-core/ls1/logs/`）

- `cargo test --offline --lib` → **633 passed; 0 failed**
- `cargo test --offline` → **829 passed; 0 failed**（22 个 `test result` 块，全部 suite exit 0）
- `cargo fmt --check` → exit 0
- `check-header-exports.ps1` → `declarations=293 exports=293`、`RESULT PASS`
- `GN_ABI_VERSION = 0x0001_0002`（U1 一次性 bump，U2–U7 未再 bump；`gn_event` 48B 与既有导出签名未变）
- Java：`NativeTableKeyWiringTest` 2/2 绿；`MappedBlockExplicitFailureTest` 4/4 绿；`MemBlockDBTest` 37/37 绿；mapped 闸门 `RESULT PASS: mappedSubBlocks=0 blocks=8 observedSubTypes=2,4`（判据取 `TEST-*.xml`，不取 Gradle 退出码）

### 三、单元落点

- U0（A13）：Java 壳接线 `MasterTable`/`NativeTableStorage`/`Table`/`TableStorage` + `NativeTableKeyWiringTest`；无 JVM 真库证据 `VERIFY U0Keys PASS count=7`、`verify-nojvm-read.ps1` exit 0。
- U1（A02）：`row_codec_memory.rs`（V3 块行 7 列、子块行 6 列、plan/commit/update）+ 头文件尾部 +3 结构 +7 导出；`mem_row_codec_no_jvm` 5。
- U2（A03）：`mem_addr_index.rs`（5 导出、`GnMemBlockDesc` 32B / `GnMemAddrBlock` 48B / `GnMemAddrRange` 32B、flags bit2=signed_space、end-based 溢出判定）；`mem_addr_index_no_jvm` 27。
- U3（A06）：`gn_mem_get_bytes_at` + `GnCrossReadResult`（32B）+ `GN_CROSS_READ_*`；`mem_crossblock_read_no_jvm` 21。
- U4（A12）：`mem_struct.rs`（plan/commit/abort、`gn_mem_rebuild_from_tables`）；`mem_struct_no_jvm` 18。
- U5（A09）：`gn_mem_set_file_bytes_chains`/`has_file_bytes_chains`/`file_bytes_chain`（24B）、`MemStore.file_bytes_chains`；`mem_file_bytes_layered_no_jvm` 9。
- U6（A11 现在一步）：`MemoryMapDB` 两个 create 入口 + `createBlock` 克隆 + `MemoryMapDBAdapterV3` 兜底抛 `UnsupportedOperationException`；`MemoryBlockDB` 读写抛 `MemoryAccessException`；测试树静态开关 `setMappedOracleForTests`；`check-l1-mem-mapped-zero.ps1`。
- U7（A14/A15）：事件类型 11–17、`GnMemEventDetail` 48B、`gn_mem_event_detail`、`record_event_detailed`、put_into 后 `BYTES_CHANGED`、`mem_struct` commit 成功路径事件；`mem_events_no_jvm` 13。

### 四、出口判据对照

规格 §4 八条逐条满足（详见 `ls1/CONTRACT.md` §3）：先红后绿、O 判据映射全绿（内核/测试树级）、`.gbf` 布局不变 + ABI append-only、无 JVM 证据（每单元纯 Rust 套件；真库 `dbdump --verify` 目前只在 U0）、不以 Java 实现充当产品能力、未翻开关默认、证据落盘、终态归属登记已按 DA176 填好（规格 §1.3、`t1-target-spec.md` §9.2）。

### 五、残余债务（不阻塞本次收口，登记于 `ls1/CONTRACT.md` §4 与片设计 §11.10）

- D1 壳接线：U1–U5、U7 的 Rust ABI 已落地，但 Java 产品壳（`NativeMemoryView`/`MemoryMapDB`/`MemoryBlockDB` 等）尚未接线调用，当前只在测试树 / Rust FFI 可达。
- D2 U4 ByteMapped 1:1 split：`gn_mem_struct_plan` 返回 `-2`（需 overlay 链编码），是唯一真实功能缺口。
- D3 A11 终态：T1 收口前的 mapped 语义下沉（`ByteMappingScheme`/地址重入/bit-mapped 逐位路径 + `-20..-23` + `gn_mem_mapped_*`）未开始（DA177 已记）。
- D4 文件字节级 O1/O2 与无 JVM 真库证据：U1–U5 无全库 `.gbf`/`.prp` 逐字节对拍；U5 R5/R6/R8、U4/U7 壳级对拍未产出。
- D5 U7 事件边界：11（ADDED）无生产者、14（MOVED）永不发、Java 派发与对象型还原、O7 未覆盖。
- D6 U2 遗留未取证项（有符号 space 负偏移、64 位近顶块、overlay、`allAddrSet` 身份、`getKey` 可见面）。
- D7 U5 记录生命周期（`reload`/`attach` 后需重推 chain 记录；写非跨节点原子；旧记录 refs 延至 detach/reload 释放）。

> **订正（2026-12-16，DA185）**：本节 D1 已于 2026-12-15 由 D1 壳接线批次闭环（单元 0–8 全绿，证据 `evidence/rust-core/ls1/D1-shell-wiring/CONTRACT.md`），上句「尚未接线调用」为当时事实、现已过期；D5 的「Java 派发」与 D4 的「U4/U7 壳级对拍」两项亦随该批次部分闭环。另：本节遗漏 **A18**（DA176 已裁「产品内显式失败」但三处产品行为零实施），现补登记为 **D8**，详见 DA185 与 `ls1/CONTRACT.md` §4。本节其余各条与历史数字不改。

### 六、不动的东西

- 不改 `.gbf` 字节布局、不翻开关默认；未新增 WAL/第二写者；未新增错误码（仅 U1 的 `-14/-15`）；未把 Java 实现当产品能力；既有 `LS-n`/`M1`–`M3` 状态不变。

## DA179 LS-4 A13 写侧残余归属裁决：另立下沉单，排在 LS-2 之后（2026-12-15）

### 一、结论

owner 裁定（2026-12-15，选「另立下沉单，排在 LS-2 之后」）：LS-4 `A13` 写侧（`AddressMap.setEntries`/`addBaseAddress`、`FileBytes.createFileBytes`/`deleteFileBytes`，当前仍留在 Java 且仅在初始化期调用）**另立下沉单**把写侧下沉 Rust，**排在 LS-2 之后**；A13 保持「阻塞」判定但不阻断 LS-2 主链推进。

### 二、理由

- A13 在 DA172「产品无 Java 引擎」口径下是产品路径阻塞：写侧仍只在 Java 初始化期可达，产品不承诺该路径即等于未下沉。
- 与 LS-2 残余（#10 记录键分配 → #17/#18 事件 → #16 失效 → #5 版本升级）不共享同一批 ABI 与验证面，单独立项可避免两片的规格/证据账混在一张单里。
- 先推进 LS-2 主链，符合既定排期（用户 2026-12-14 确认的 LS-2 顺序）。

### 三、影响与落账

- `docs/programdb/inventory/2026-12-14-ls4-index-filebytes.md`：A13 行与 §2 阻塞表行、§3 第 4 条加注「2026-12-15 DA179：owner 裁定另立下沉单，排在 LS-2 之后」。
- `docs/programdb/inventory/2026-12-14-SUMMARY.md` §2 对应行同步。
- 下沉单的规格、ABI（是否新增导出/结构/错误码）、证据面与验收判据**尚未立项**，不得据本裁决把 A13 记成「已解」。

### 四、未决

- A13 下沉单排期与规格待立（位于 LS-2 之后）。
- LS-2 顺序推进中仍开放的人裁项：#17/#18 事件粒度（DA174 是否已足）、#7/#8/#9/#12/#14/#15/#19/#21 归属与门槛、阻塞门槛（LS-2 §8-3）、`StringDiff`/`CommentChangeRecord` 终态。

### 五、不动的东西

- 不改代码、不改 `.gbf` 布局、不翻开关默认、不新增 ABI；LS-4 A13 的阻塞状态不改写为已解。

## DA180 LS-2 #17/#18 事件路线 owner 裁决：壳提交完成事实、内核拥有事件面；已删对象 oldValue 由壳侧同次调用保留（2026-12-15）

### 一、裁决（owner，2026-12-15）

1. **#17 `CODE_*` 产生路线**：选「**壳提交完成事实，内核拥有事件面**」——内核新增操作级导出（块聚合 `block_added`、区间删除 `range_removed`、逐行替换 `row_replaced` 三个事实提交），类型（18/19/20）、顺序、`visible` 快照、队列、详情归内核；Java 壳在六处既有调用点提交「哪块/哪段/哪行变了」（键 + 打包地址），不新增第二套编排。不选「全量编排下沉 Rust」，不绑定 #9/#10/#15。
2. **#2239 `clearCodeUnits` 的 `CODE_REMOVED` oldValue**：选「**壳侧同次调用内保留旧对象引用**」——派发在同一写锁内同步完成，壳把删前 `CodeUnit` 引用带进 `ProgramChangeRecord`；不选 `oldValue=null` 偏离，不选「壳侧重构只读对象」。

### 二、理由

- 六处发点的操作级语义（块聚合、delay-slot `maxAddr` 修正、条件删除、区间预扩展、逐行替换）无法由行级 PUT/DELETE 事件还原（`CodeManager.java:629/683/1971/2127/2239/3423`）。
- 路线一（壳提交事实）与 DA174「产生规则/类型/顺序/参数归 Rust、Java 只派发」相容的最低成本落法：事件面在 Rust，壳只传自己已经算好的地址键/范围；全量编排下沉会牵动 #9 地址键（DA123 留 Java）、#10 键分配、#15 cache。
- oldValue 身份不可跨 FFI 传递；同一次写锁内同步派发时壳持有 `cu` 引用，`assertSame` 级对拍可实现，且不需要新增 Java 语义。

### 三、技术裁量（lead，待单元设计稿确认）

- 详情载体：两端打包地址（LS-1 同款 `(space<<48)|offset`）+ 主行 key 兜底；超限不得静默变无地址事件。
- `RESTORED` 单侧派发与 `ProgramDB.setEventsEnabled` 双轨 gate 同步点。
- 统一单 poll 消费者落点（现 `MemoryMapDB.dispatchNativeEvents` 已在消费并丢弃 1–8/10/11/14 型）：须在 #17 接入前统一，不得起第二个 poll 消费者。
- 抑制期留队（DA175 不丢）的清理协议与边界。

### 四、未决

- 单元拆法（勘察建议 E1 内核事件面 / E2 壳接线与 gate 同步）与设计单立项待落。
- #18 gate 同步、统一派发器是否先于 E1 先行，由 lead 按排期定。

### 五、不动的东西

- 不改既有 1–17 事件类型编号与 `gn_event` 48B / `GnMemEventDetail` 48B 布局；不改 `.gbf`；不翻开关默认；不把 `CodeUnit` 构造搬进内核。

---

## DA181 · LS-2 #10 记录键账目两项裁决（owner，2026-12-15）

### 一、裁决

1. **`deleteAll` 整表清空后的键高水位**：选「**新增清表重置导出，整表清空后高水位回到 0**」——与 Java `Table.deleteAll()` 口径一致（`db/Table.java:778,1636`：`maximumKey = Long.MIN_VALUE`，下次 `getKey()` 返 0）；只对「整表清空」这样一次显式操作重置，不违反「删除单行不回退」不变量（`db/Table.java:1484-1566`）。选它而不是「内核不回退、Java 也不重置」或「登记冲突暂不动」。
2. **#10 收口范围**：选「**只收 native 白名单表**」——白名单 = `DBRecordCodec.isSupported(schema)` 的长键表且排除 master schema（`Ghidra/Framework/DB/src/main/java/db/NativeTableStorage.java:573-578`）；非白名单表（非长键表 / 索引表 / 主表）的记录键分配归各自片（LS-4 / LS-5c 等），在本片证据里登记「范围外」，不阻断 #10。

### 二、理由

- 现行 native `deleteAll`（`db/Table.java:1625-1637`）只把 Java 镜像 `maximumKey` 写成 `Long.MIN_VALUE`，内核 `Engine.max_key` 只有 `max_key_dirty` 标记（`native/ghidra-native/src/db/btree/engine.rs:3060-3077`，仅 undo/redo 路径置脏）才重读 master col7；整表清空后内核缓存仍是旧高水位，两条路径账目分叉。新增内核重置导出让「整表清空 + 高水位归 MIN + master col7 持久化」三步在同一处原子完成。
- #10 的账面义务对象是 LS-2 三张长键表（Listing/Instructions/Data 等都在 native 白名单内）；把非白名单表拉进来会牵出表级 create/delete ABI 与 LS-4/LS-5c 的键形态问题，超出 #10 范围。

### 三、技术裁量（lead，待单元设计稿落定）

- 新导出形态：append-only 增加 `gn_table_clear_keys(table)`（候选名，最终名由设计稿定），语义 = 把该表 `max_key` 置 `i64::MIN` 并在已绑定 master 时把 master col7 写为 MIN（走普通长键写路径，进同一 Bmgr 事务 / journal）；未绑定表只清引擎缓存。错误码沿用既有，不 bump `GN_ABI_VERSION`。
- Java 接线：`Table.deleteNativeAll`（`db/Table.java:1625-1637`）在内核导出接入后走该导出，不再只改 Java 镜像；`Table.getKey()` native 分支继续只调 `storage.allocKey()`。
- 门禁重定义：`docs/programdb/tools/verify-code-m1.ps1:217-234` 的 `rowcodec-key-allocation-single` 判据已过期（现判据查 `gn_code_*key*` 零命中 + `Table.getKey()` 内含 `getMaxKey()`），重定义为：native 分支必须调 `allocKey()`、`maximum+1` 只允许在 `storage == null` 分支、master col7 持久化点唯一（`engine.rs:3087-3097`）、并加变异红测。
- 测试补齐：undo/redo 键复用用例（现只有 abort：`native/ghidra-native/src/tests/key_reuse_ffi.rs`）、`deleteAll` 后 `getKey()==0` 且跨 reload 保持、put 与 col7 在异常路径下的账目一致性用例、`i64::MAX` 回绕用例（`Table.java:911`）。
- 本单元不动：是否切 `getMaxKey()`（保持 U0 裁定 D1 不切）、`alloc_key` 仍是 peek 不预留、多 handle/多线程协调（另立）、双事件源（`alloc_key` 发 `GN_EV_GET_KEY` + Java `TraceSink.event`）留待 #17 统一派发时处理。

---

## DA182 · LS-2 #17/#18 事件片单元设计定稿与 ABI／派发裁量（lead，2026-12-15）

### 一、决定

1. **单元拆分采用设计稿四单元**（`docs/programdb/design/t1-ls2-code-events-design.md`）：E0 统一单消费者派发器 + gate 分流（`ProgramDB` 级 `NativeEventDispatcher`，`MemoryMapDB.dispatchNativeEvents` 改委托）；E1 内核事件面（类型 18/19/20、三个操作级事实提交导出、`gn_code_event_detail` + `GnCodeEventDetail` 48B）；E2 Java 壳接线（`NativeMemoryView` 绑定、`CodeManager` 六处提交事实、old cu 同锁侧通道、二选一开关）；E3 测试与证据。路线仍按 DA180（壳提交完成事实、内核拥有事件面），不开新题。
2. **ABI minor bump**：`GN_ABI_VERSION` 由 `0x0001_0002` bump 到 `0x0001_0003`，Java `NativeMemoryView.EXPECTED_MINOR=3` 同步；major 不变。理由：add-only 新增 4 个符号与 1 个 48B 结构体，精确版本比较本是拒绝陈旧 DLL 的机制；不选「与 0x0001_0002 DLL 共存的可选绑定」路线。既有 `gn_event` 48B / `GnMemEventDetail` 48B / 1–17 类型编号一字不动。
3. **O-A gate 薄镜像：不做**。`DomainObjectAdapter.setEventsEnabled` 与内核 `gn_events_set_enabled` 本体不动；统一派发器以 `gn_event.visible` 为唯一派发依据；RESTORED 以 Java 侧为唯一产品来源，内核 kind=9 去重规则见设计 §6.2（只允许一条到监听器）。#16 残差并入 E0：`visible=0` 的 BYTES 事件走失效-only（`memoryChanged`，不调 `setChanged`），`GN_EVENT_NO_KEY`/无 detail 的 BYTES 也失效-only + 降级计数；派发器以 `pollEvents(...,false)` 全量取批再按 `visible` 自筛（`visibleOnly=true` 会让抑制期 BYTES 不可见）。
4. **O-B 导出签名：保持** `int32_t` 返回 + `int32_t *err`（成功写 `*err=0`），**不改成直接返回 int64 seq**；seq 由提交后同锁内 detail 取回。
5. **O-D 1–8 行事件：维持丢弃但计数**，不在本片扩大到监听器；若后续片需要另立单。
6. **顺序**：E0 先行、E1 可并行；E2 等 E0+E1 绿；E2 第 6 处（`replaceDataTypes`）等 #10 当前批次收口后再动。

### 二、证据与依据

- 设计稿：`docs/programdb/design/t1-ls2-code-events-design.md`（12 节、352 行）。
- 依据：DA174（Q1 严格逐事件顺序）、DA175（队列不丢）、DA180（路线）、契约 §10.2 订正（`docs/programdb/rust-core-boundary-contract.md:360-404`）、#16 勘察（LS-2 盘点 #16 行回填）。
- 测试开关：仍挂 `ghidra.db.nativeMem.enabled`（默认 false），测试经 `docs/programdb/tools/native-mem.init.gradle` 打开；不改默认、不改 `.gbf`。

### 三、未决／留待实现

- E0/E1 实现派发与红绿证据（`docs/programdb/evidence/rust-core/{e0,e1,e2,e3}/CONTRACT.md`）。
- `ProgramDB.commitCodeFact` 的 `ThreadLocal` 侧通道同锁/同线程断言与栈空即停车的实现细节由 E2 落地时钉死。

---

## DA183 · LS-2 #5 `ContextTable` 版本升级 owner 裁决：登记为壳侧编排，暂不迁内核（owner，2026-12-16）

### 一、裁决

- 选「**登记为壳侧编排，暂不迁内核**」：`ContextTable` 是否存在、缺失时按需 `createTable`、schema 版本检查与 `VersionException(upgradable)` 抛出入时机继续归壳侧 adapter（`PrototypeManager`），不作为内核缺口立项；LS-2 本片此条按「登记」收口，盘点表 #5 状态改为「不阻塞（登记）」，依赖登记为 `LS-5` schema 版本语义。

### 二、理由

- DA175 已裁：引擎只暴露存储版本值（只读版本入口），判定与升级留在 adapter/壳侧；`ContextTable` 的版本检查（`PrototypeManager.java:531-534`）本身就是壳侧判定，迁入内核会与 DA175 冲突。
- 契约 §10.2 不变量 4：不替 Java 决定 `ContextTable` 是否存在（按需 `createTable` 是 Java 侧语义）；片设计 §1.2 记本语料（npp/shell32 62 张表）`ContextTable` 不存在，片设计 §5 停车 3 已把「新语料出现 `ContextTable`」列为停车复核条件。
- 现状证据：`PrototypeManager.java:110`（CREATE 建表）、`:525-535`（缺失即建表；UPDATE 且版本≠1 抛 `VersionException(true)`；不可升级抛 false）、`:122-165`（UPGRADE 经 scratch-pad 重建 + `convertString`）。

### 三、不动的东西

- 不改 `PrototypeManager.java` / 内核；Rust 侧不新增建表/版本升级导出、不 bump `GN_ABI_VERSION`；不改 `.gbf`；不把「无 Java 引擎」的壳侧编排问题转成内核工作。

### 四、未决

- 无。若后续语料出现 `ContextTable`，按契约 §10.2 停车 3 停并复核；LS-5 做 schema 版本语义时若需要下沉，另立单。

---

## DA184 · LS-2 残余 8 条 owner 裁决：全部登记为后续依赖、不阻断 LS-2 收口（owner，2026-12-16）

### 一、裁决

- 选「**全部登记为后续依赖、不阻断 LS-2 收口**」：LS-2 现存 8 条发行阻塞（#7/#8/#9/#12/#14/#15/#19/#21）按下列归属登记为后续片/裁决依赖，**不改阻塞判定口径**，但不阻断 LS-2 本片收口；LS-2 本片按登记收口。
- 归属登记：
  - #7 `StringDiff` 差分文本产生/恢复 → 注释历史片/Java 侧真理（契约 §10.2 不变量 3 明留 Java）。
  - #8 `CommentChangeRecord`/undo 可见效果 → 事务/undo 内核单元。
  - #9 地址键→记录键算术 → `LS-4`（`AddressMapDB`）/UC-C2。
  - #12 反向/多区间旧合并 → `LS-4` 反向/有界索引流。
  - #14 内存行/mapped span 排除结果 → `LS-1` Memory mapped span 语义。
  - #15 `CodeUnitCache`/`DbCache` 身份 → `CodeUnitFactory`。
  - #19 `Code Unit Property` 可见效果/事件 → 共享属性表切片。
  - #21 `LS-2b` before/after R? 对拍缺口 → `LS-4` 索引流/`LS-1` 变长键边界（补对拍）。

### 二、理由

- 8 条分别落在其他片或既有 Java 真理口径内，继续由 LS-2 单点推进会撕裂片边界；DA179 已对 LS-4 A13 采用「保持阻塞判定、不阻断 LS-2」同型口径。
- 各条依赖在盘点表内已有明确出处（见 `docs/programdb/inventory/2026-12-14-ls2-listing.md` 主表对应行与 §2 表）；登记不豁免依赖项本身。

### 三、不动的东西

- 不改代码 / ABI / 开关默认 / `.gbf`；不改 #7/#8 的 Java 真理口径；不改 #21 的 R? 判定。

### 四、未决

- 各依赖片按各自立项收口；#7/#8 若进入产品路径，另立裁决/单。

---

## DA185 LS-1 文档订正：D1 壳接线闭环回填、A18 终态未实施登记为 D8（2026-12-16）

### 一、背景

按 T1 目标复核 LS-1 实现（owner 指示「根据 t1 目标，现在检查一下 ls-1 的设计有实现」）时发现两处账实不符，本次只做文档订正，不改代码：

1. **D1 已闭环但四处仍写「未接线」**：D1 壳接线批次（设计 `design/t1-ls1-d1-shell-wiring-design.md`，单元 0–8）已于 2026-12-15 全部落地并提交，而 `ls1/CONTRACT.md` §4、片设计 §11.10 注、契约 §10.6 状态行、DA178 §五仍写「Java 产品壳未接线调用」；`D1-shell-wiring/CONTRACT.md` 头部仍写「进行中（部分单元已绿）」，设计稿头部仍写「设计草案，未落地」。
2. **A18 已裁终态却零实施、且无残余登记**：DA176 判 A18 `rebuild` 为「产品内显式失败」（规格 §1.3、`t1-target-spec.md` §9.2、契约 §10.6 内核必须提供第 9 条），但三处产品行为均未落地，DA178 §五与 `ls1/CONTRACT.md` §4 的残余清单只有 D1–D7，A18 不在其中——既不是「已做」，也没有「待做」的账。

### 二、事实核实（HEAD `feae61c345`，2026-12-16）

**D1 闭环**（九单元全绿，四元组取本批绿日志与当时 XML）：

| 单元 | 内容 | 提交 |
|---|---|---|
| 0/1/2/7 | ABI minor 前置（`EXPECTED_MINOR=2`）、绑定骨架与结构体常量、U1 行编解码、U7 事件详情绑定 | `4d33ec76d3` |
| 3 | U2 地址索引（推索引 / 命中还原 / 失效重推） | `4cd0d66eb0` |
| 4 | U3 跨块读（`gn_mem_get_bytes_at`，`NO_BYTES` 同型同文异常、`NOT_SERVED` 按 `end_addr` 恢复 Java 循环） | `97e2db18c1` |
| 5 | U4 结构操作（`structPlan/Commit/Abort` + `rebuild_from_tables` 接 split/join/convert/remove） | `a0e17d83d4` |
| 6 | U5 FileBytes 链记录（随镜像 attach/reload 重推） | `79459f56b1` |
| 8 | U7 事件派发（poll → detail → 既有 `fire*`，suppressed 不派发、内核门独立） | `92efb935a1` |

证据：`evidence/rust-core/ls1/D1-shell-wiring/CONTRACT.md` §1/§2 与 `logs/unit*-green.log`、`logs/unit*-regression.log`。

**A18 未实施**（产品源码三处均无显式失败守卫）：

- `Ghidra/Framework/DB/src/main/java/db/Table.java:540` `rebuild(TaskMonitor)`：无 `UnsupportedOperationException`，native 分支走 `storage.isConsistent(monitor)`。
- `Ghidra/Framework/DB/src/main/java/db/DBHandle.java:201` `rebuild(TaskMonitor)`：仍逐表 `table.rebuild(monitor)`（`:204`）。
- `Ghidra/Features/Base/developer_scripts/ConsistencyCheck.java:82`：仍 `success = dbh.rebuild(monitor);`，未改为「报告本构建不支持 rebuild 并停止」。

### 三、订正项（本次落字）

| # | 文件 | 原表述 | 订正后口径 |
|---|---|---|---|
| 1 | `evidence/rust-core/ls1/CONTRACT.md` §4 D1 | 「Java 产品壳未接线调用…只在测试树/Rust FFI 可达」 | 保留原文 + 订正注：**D1 已闭环**（2026-12-15，单元 0–8，证据与提交见上） |
| 2 | 同上 §4 | 残余只有 D1–D7 | **新增 D8**：A18 产品内显式失败三处未实施（终态归属仍按 DA176，不改判） |
| 3 | 同上 §4 D4/D5 | 「U4/U7 壳级对拍未产出」「Java 派发…未覆盖」 | 部分闭环：`MemoryMapStructureNativeTest` 4 例、`MemoryEventDispatchNativeTest` 3 例（native/oracle 双环境）已产出；**全库 `.gbf`/`.prp` 逐字节对拍仍缺**；D5 残余收窄为 11 无生产者、14 永不发、`fireBlockAdded` 树投影、对象型 old/new 还原、O7 |
| 4 | `evidence/rust-core/ls1/D1-shell-wiring/CONTRACT.md:1,3` | 「进行中（部分单元已绿）」 | **已收口**：九单元全绿并提交；Gradle 本次未重跑，四元组以本批绿日志为准 |
| 5 | `design/t1-ls1-d1-shell-wiring-design.md:1,3` | 「设计草案，未落地」 | **已落地**；落点/偏差以证据契约 §2 为准（含 `GnMemBlockRowV3` 72B/align8 订正、单元 4/5/6/8 偏差） |
| 6 | `design/l2-slice-memory-design.md` §11.10 注 + §11.10 `rebuild` 行 + §11.11 | D1「未接线」；`rebuild` 留 Java / 按收益停车 | D1 标已闭环；新增 D8 行；`rebuild` 两处加订正注（DA176 改判产品内显式失败，实施未做） |
| 7 | `rust-core-boundary-contract.md` §10.6 状态行 + 第 9 条 | 残余 D1–D7（含壳接线） | 残余 **D2–D8**（D1 已闭环）；第 9 条 A18 标「截至 2026-12-16 未实施，登记 D8」 |
| 8 | `design/t1-ls1-memory-spec.md` §1.3 A18 行、`design/t1-target-spec.md` §9.2 A18 行 | 只写终态行为 | 各加实施状态注：**未实施**，残余登记 D8（DA185） |
| 9 | `inventory/2026-12-14-ls1-memory.md` A18 行、`inventory/2026-12-14-SUMMARY.md` §2.2 与 §3 第 11 项 | A18「不阻塞（测试树可用即可）」；三项停车仍列待裁决 | 加回填注：DA176 已裁、A18 终态为产品内显式失败且未实施（D8）；LS-1 阻塞 9 条（A11 入列）、U0–U7 已落地、D1 已闭环 |
| 10 | `decision-log-da153-slices.md` DA178 §五、`STAGE-INDEX.md` §4.1 注 | D1 未接线 / 残余 D1–D7 | DA178 加订正注（正文与历史数字不改）；STAGE-INDEX 追加 DA185 更新注 |

### 四、复核证据（2026-12-16，lead 亲自运行，日志 `evidence/rust-core/ls1/recheck-20261216/`）

- `cargo test --offline --lib` → **634 passed; 0 failed**（`lib-test.txt`，exit 0）
- `cargo test --offline` → **843 passed; 0 failed**（24 个 `test result` 块，`all-tests.txt`，exit 0）
- `cargo fmt --check` → exit 0（`fmt-check.txt`）
- `check-header-exports.ps1` → `declarations=298 exports=298`、`RESULT PASS`（`header-check.txt`）
- `check-l1-mem-mapped-zero.ps1` → `RESULT PASS: mappedSubBlocks=0 blocks=8 observedSubTypes=2,4`（`mapped-gate.txt`）
- `GN_ABI_VERSION` 现值 **`0x0001_0003`**（`native/ghidra-native/src/lib.rs:52`，LS-2 E1 按 DA182 bump）；LS-1 批次当时的 `0x0001_0002` 与 633/829/293 为 DA178 历史读数，不回改。
- **Gradle 未重跑**：D1 的 Java 四元组取本批 `logs/unit*-green.log` 与当时 XML（测试期 XML 会被后续运行覆盖，现盘上仅存 LS-2 事件片与 `MemoryEventDispatchNativeTest` 等最近一次运行的结果）。

### 五、同类滞后（本次未改，登记待裁）

`U0`–`U7` 八份单元设计稿的状态行仍写「设计 / 设计草案 / 先红后绿尚未执行」（`design/t1-ls1-u0-g1-shell-tail-design.md:3`、`u1:3`、`u2:5`、`u3:5`、`u4:3`、`u5:4`、`u6:4`、`u7:4`），而 DA178 已记其全部落地。这与本次订正的 D1 设计稿头部属同一类滞后，但不在 owner 本次指定的两项（A18 漏登记 + D1 四处滞后）范围内，故只登记不改；是否一并回填由 owner 决定。各单元的实施事实与证据以 `evidence/rust-core/u0..u7/CONTRACT.md` 为准，不受设计稿状态行影响。

### 六、不动的东西

- 不改代码、不改 ABI、不翻开关默认、不改 `.gbf` 布局；不改 DA176 对 A18 的终态裁定（仍为产品内显式失败，不得登记「终态留 Java」）。
- 不改 DA178 正文与历史数字、不改 `U0`–`U7`/`M1`–`M3` 的完成状态、不改 `LS-n` 编号。
- D8 只是「已裁未做」的残余登记，**不构成开工授权**：实施仍须按契约 §1.2 先红后绿与 §10.6 证据口径另立单元。

---



## DA186 LS-1 收口裁决落字：Q1 下沉内核、Q2 补 overlay 链编码、Q3 登记后续片依赖、Q4 掩码后逐字节（2026-12-16）

### 一、背景与裁决

owner 就 `design/t1-ls1-closeout-spec.md` §5 三问与 D4 对拍口径作出裁决：

| 问 | 裁决 |
|---|---|
| Q1 产品壳内 Java 回退通道（收口单 §1.2 A 类六处）终态 | **下沉内核（a）**：语义彻底归 Rust；不登记「终态留 Java」T1 例外。C2 逐条处置（`getBytesJava` 循环、`tryNativeStructure` false 分支、`getBlockDBNative` 交回 Java、结构操作 Java oracle、写路由 Java 分发；默认 false 开关翻另立单）。 |
| Q2 D2 语义分叉（`native/ghidra-native/src/db/mem_struct.rs:909-912` ByteMapped 1:1 split 返回 -2） | **补 overlay 链编码（a）**：内核接受 1:1 split，产品与 oracle 归一（C4）。 |
| Q3 O7 与事件 11/14 是否在 LS-1 内覆盖 | **登记后续片依赖（b）**：不阻断 LS-1 收口，按 DA184 同型口径登记（须给依赖片与解除条件）。 |
| Q4 D4 全库逐字节对拍口径（与 DA27 冲突） | **掩码后逐字节比较（a）**：掩码墙钟时间戳、随机 fileId、程序 id、日期文本等已知非确定字段后逐字节比较。 |

### 二、落字位置

- `design/t1-target-spec.md` §9.2.2（新增：Q1–Q4 表 + 约束 5 登记三条）
- `rust-core-boundary-contract.md` §10.6（新增「回退处置与后续片登记」四条）
- `design/l2-slice-memory-design.md` §11.10（追加 DA186 注）
- `STAGE-INDEX.md` §4.1（追加 DA186 更新注）
- `evidence/rust-core/ls1/CONTRACT.md` §4（D2/D3/D4/D5 行加注）

### 三、现状（落字时）

- C1（D8 A18 显式失败）已实施，提交 `d80879682e`；C3 之 D6 已补，提交 `c1dfbc3297`；D4 已产出 cmd.exe 语料差异归因（部分），提交 `2ee91b48f7`（HEAD）。
- 待开工：C2（A 类六处下沉内核）、C4（overlay 链编码）、C5（mapped 下沉）、C3 剩余（D4 第二语料 + 真库 `dbdump --verify` + U5 R8）；C6 按 Q3=b 登记。
- 按约束 5，Q3 登记须给依赖片与解除条件：O7→分析调度/内置分析器片（解除：该片落地 O7 判据并取证）；事件 11→addBlock 内核路径（解除：addBlock 接内核产生 11 并补齐树投影/对象型还原）；事件 14→事件模型片（改判须单独定调）。

### 四、不动的东西

- 本次为 C0 文档落字；不改代码/ABI/默认开关/`.gbf` 布局。
- 不把 Q1 登记为「终态留 Java」；不把 Q2 裁为「产品拒绝」；不把 O7/事件 11/14 纳入 LS-1 收口判据；不沿用 DA27 的永久整文件 sha 门禁口径。

---

## DA187 C2/C5 实施裁决：D-1..D-6 方案 A、M-DEC-1..7 按设计建议（2026-12-16）

### 一、背景与裁决

owner 对 C2 回退处置设计（`design/t1-ls1-c2-fallback-disposition-design.md` §5）与 C5 mapped 下沉设计（`design/t1-ls1-c5-mapped-sink-design.md` §5）的待裁点作出裁决：

| 问 | 裁决 |
|---|---|
| C2 D-1 ABI 形态与 minor bump | **方案 A**：append-only 新导出 + 结构体追加 + `GN_ABI_VERSION` minor bump 到 `0x0001_0004`（同步头文件、`NativeMemoryView.EXPECTED_MINOR=4`、header 基线） |
| C2 D-2 结构路径内核不可用/`-1`/`-12`/`-13` 异常类型 | **UnsupportedOperationException**（A18 同型显式失败） |
| C2 D-3 跨块读块内 Uninitialized span 内核表示 | **新增独立 status**（不复用 NOT_SERVED） |
| C2 D-4 薄壳门禁白名单 | **登记四项**：`lastBlock` 身份缓存、`ensureNativeReadImages`/`ensureNativeImage` 镜像预挂载、代际记账、句柄映射 |
| C2 D-5 C2/C5 过渡口径 | **接受显式失败过渡**（C5 落地前 mapped 读写与 FileBytes-live 未覆盖段显式失败） |
| C2 D-6 结构路径 `-12/-13` 口径 | 确认其在 `mem_struct.rs` 实测不可达，按**内核错误→显式失败**处理 |
| C5 M-DEC-1 mapped 源地址进内核 | **(a) 壳侧解码**传 `(space_id, offset)` |
| C5 M-DEC-2 minor bump | 升到 `0x0001_0004`（与 C2 D-1 同一 bump） |
| C5 M-DEC-3 bit-mapped 位序 | **LSB-first**（以 oracle 源码为准） |
| C5 M-DEC-4 mapped=0 闸门改判 | **owner 签字后**执行，签字前不改脚本/判定结果 |
| C5 M-DEC-5 `-20` 语义边界 | `-12`＝旧路径不服务，`-20`＝新路径能力缺失（单一映射） |
| C5 M-DEC-6 C4/C5 编码面归属 | 编码器落 **C4**，C5 复用，禁止双写 |
| C5 M-DEC-7 环检测差异 | native 显式 `-21` 为准，登记 oracle 构造未抛差异，不改 oracle 源码 |

### 二、落字位置

- `design/t1-ls1-c2-fallback-disposition-design.md` 状态行（owner 已裁，实施立项）
- `design/t1-ls1-c5-mapped-sink-design.md` 状态行（owner 已裁，实施立项）

### 三、现状（落字时）

- C0（DA186）落字 `56f779f3d4`；C1（D8）`d80879682e`；C3 之 D6 `c1dfbc3297`、真库无 JVM 证据 `2bb566b3b9` + 状态回填 `48e6a4b021`（HEAD）；D4 部分 `2ee91b48f7`。
- C2 设计稿、C5 设计稿、薄壳门禁 `check-thin-shell.ps1` 与豁免表、`evidence/rust-core/c2/CONTRACT.md` 随本轮裁决一并提交；门禁基线 FAIL：total=743 exempted=157 unexempted=586（R1=252 R2=81 R3=89 R4=44 R5=51 R7=226）。
- 待开工：C4 overlay 编码先行；C2a/C2b/C2c（可并行）→ C2d → C2e → C5 → C2f；C3 剩余（D4 第二语料 + 真库 `dbdump --verify` + U5 R8）；C6 按 Q3=b 登记后续片。

### 四、不动的东西

- 不改 `.gbf`/`.prp` 布局；不翻 `ghidra.db.nativeMem.enabled` 默认 false；不新增第二写者/WAL。
- 不改 DA176/DA186 裁定；不把 Java oracle 当产品能力。
- 本次落字不改产品代码/ABI 值（ABI 变更随实现单元 append-only + bump）。

---

---

## DA188 LS-1 收口两项 owner 裁决：C2b 开关关结构回归恢复 Java 路径、C5 M-DEC-4 闸门改判签字（2026-12-16）

### 一、背景与裁决

| 问 | 裁决 |
|---|---|
| C2b 开关关结构操作回归（C2f 实测：开关关导入 PE 时 `PeLoader.java:670` 的 join 被 catch 吞掉，.data 拆成两个块，与旧基线全库对拍 db.1/db.2 出现 11034/16464 字节差异；设计 §A6/§6 要求「开关关行为逐字节不变」） | **恢复开关关的 Java 结构路径**：Java 结构算法回到产品码，仅开关关（`ghidra.db.nativeMem.enabled=false`）使用；开关开仍纯内核、不可用即显式失败；重跑 D4 开关关逐字节对拍与 C2b 测试。 |
| C5 M-DEC-4 mapped=0 闸门改判 | **签字，按 `docs/programdb/evidence/rust-core/ls1/C5e/gate-rewrite-proposal.md` 提案执行**：保留 unknown∉{0,1,2,3,4} 与 blocks>0 硬判定；mapped 出现须 `-CrossCheck` 对拍证据一致（corpus 同一、mappedSubBlocks 计数相等、schemes 集合、compared=true/result=PASS/dbSha256）；保留 `-SelfTest` 并新增 mapped 无证据→FAIL 与 mapped 有证据→PASS 两例；mapped-gate.json 增 `mode=negative|positive`。 |

### 二、落字位置

- `decision-log-da153-slices.md`（本条）
- 前置证据：`docs/programdb/evidence/rust-core/c2/C2f/`（C2b 开关关回归证据 d4-switchoff-workload/）、`docs/programdb/evidence/rust-core/ls1/C5e/`（提案与对拍证据）

### 三、现状（落字时）

- HEAD `533b9ff22f`（C5d）；C5e/C2f/C3 证据与工具改动尚未提交。
- C2f 门禁读数（豁免表更新后）：total=793 exempted=191 unexempted=602；R1=276 R2=85 R3=109 R4=44 R5=48 R7=231；RESULT FAIL。
- 待做：C2b 开关关结构修复（新单元 C2g）→ 重跑 D4 开关关逐字节对拍（原负载含 split/join）→ C5e 闸门改判执行与两语料闸门 → C3 剩余（D4 第二语料、真库 `dbdump --verify`、U5 R8）→ 台账回填。

### 四、不动的东西

- 不改 `.gbf`/`.prp` 布局；不翻 `ghidra.db.nativeMem.enabled` 默认 false。
- 不把 Java oracle 当开关开时的产品能力；不推翻 DA176/DA186/DA187。

---

## DA189 LS-1 收口两项 owner 裁决：D10 登记 Java oracle 缺陷、npp 容器 4 页差须定位修复（2026-12-16）

### 一、背景与裁决

| 问 | 裁决 |
|---|---|
| C5e D10：Java oracle `ByteMappingScheme.java:290-296` 对 127:127 块短写（2 字节）抛 `IndexOutOfBoundsException`（未截到 `len-cnt`），源未改；native 写成功且读回正确 | **登记为已知 Java oracle 缺陷，native 保持更宽松，不改 Java/产品码**；workload 以合法 0x7F 整模式写保持两腿一致，差异证据 `ls1/C5e/full-db-bytecompare-mapped/attempt1-partial-127-write/` |
| C3 第二语料 notepad++.exe 开关开腿（内核写）`.gbf` 确定性比开关关腿（Java 写）少 16384 B（4 页）：db.1 20267008 vs 20250624、db.2 20283392 vs 20267008；行内容掩码/digest 全一致，DB.jar 未变，成因未定位 | **要求定位/修复后再收口**（不接受为非语义分配差异） |

### 二、落字位置

- `decision-log-da153-slices.md`（本条）
- 证据：`docs/programdb/evidence/rust-core/ls1/C5e/CONTRACT.md` §4 D10（已注明裁定）；`docs/programdb/evidence/rust-core/ls1/d4/full-db-bytecompare-npp-c2g/`；后续定位证据落 `docs/programdb/evidence/rust-core/ls1/d4/npp-page-diff/`

### 三、现状（落字时）

- HEAD `533b9ff22f`（C5d）；C2g/C5e/C3 证据与工具改动未提交；C5e D6（实库 native mapped 读腿 `realdb-native/`）已补。
- 待做：npp 4 页差定位/修复与复跑 → 台账回填（ls1/CONTRACT.md、STAGE-INDEX、l2-slice-memory-design.md §11.10/§11.11）→ 统一提交 → goal 收口。

### 四、结果（2026-12-16 同日）

- npp 4 页差已定位并修复：根因＝内核变长 B-tree `put_variable_body` 更新放不下时同叶 remove+重插，未按 Java `VarRecNode.updateRecord`（`db/VarRecNode.java:326-330`）删除（含 unlink/根收缩/父键修复）后从根重新下降；修复 `native/ghidra-native/src/db/btree/engine.rs`（`put_variable_body` + `delete_variable_in_cache`），回归 `btree/tests.rs` `oversized_update_redescends_into_the_previous_leaf`，lib 636 passed，修复后 npp 两腿 `.gbf` 尺寸相等 20267008/20283392、cmd 回归一致、掩码 `MASKED-IDENTICAL`、R8 PASS。证据 `ls1/d4/npp-page-diff/`、`full-db-bytecompare-cmd-pagefix/`、`c3/nojvm-postwrite-npp-pagefix/`。
- 台账已回填：`ls1/CONTRACT.md` §4.2、`STAGE-INDEX.md`、`l2-slice-memory-design.md` §11.11；随后统一提交并收口 goal。

### 四、不动的东西

- 不改 `.gbf`/`.prp` 布局；不翻开关默认；不把 Java oracle 当开关开时的产品能力；不推翻 DA176/DA186/DA187/DA188。

---

## DA190 LS-1 收口残余债务处理轮：B-tree 边界修复、C2 604 分桶、D5/D6/D7 取证与登记（2026-12-16）

### 一、处理结果

| 残余项 | 结论 | 证据 |
|---|---|---|
| 变长 B-tree 其它边界（叶合并/根收缩/连续分裂） | **闭合**。反查出 1 处与 Java 不一致：叶分裂后目标叶仍放不下时 Java `LongKeyRecordNode.putRecord`（`db/LongKeyRecordNode.java:353-354`）递归重试并再分裂，Rust 原直接 `Err(-101)`。修 `native/ghidra-native/src/db/btree/engine.rs`（`put_variable_body` 分裂后失败则 `notify_insert=false; id=root; path.clear(); continue;` 从新根重下降）。5 个新测（`btree/tests.rs:2144/2176/2260/2319/2399`），红 25 passed/1 failed（`Err(-101)`）→ 绿 26 passed，lib **641 passed**，fmt exit 0。其余边界对照 Java 一致并测试钉住 | `ls1/btree-boundaries/CONTRACT.md` |
| C2 薄壳门禁未豁免 604 处 | **已全量分桶，待 owner 裁决与后续单元**（只盘点，未改工具/豁免表/产品码）。A 真实剩余 Java 语义/回退 280（46.4%）、B 门禁过度计入壳侧编组/簿记 299（49.5%）、C 开关采样/测试注入 25（4.1%）。第一刀（无需 owner）C2h「镜像编组下沉内核」`pushNativeFileBytesChains`(16)+`pushNativeMappedSubs`(11)+`pushNativeProjectionKeys`(5)，预期 604→572。owner 裁决 6 项见 CONTRACT | `c2/C2-debt/CONTRACT.md`、`thin-shell-allhits.log` |
| D5 事件边界 | 事件 11 无生产者、事件 14 永不发、`fireBlockAdded` native 树投影——按 DA186 Q3=b 归后续 addBlock 内核路径/事件模型片（仅方案未实施）；O7 归分析调度片。对象型 old/new 还原现有派发已实现，补 3 测（`MemoryEventDispatchNativeTest.java` 4→7 例），XML 7/0/0/0 | `ls1/events-debt/CONTRACT.md` |
| D6 残余 | D6-b `allAddrSet` 身份：原注「既有 Java 测试覆盖」不成立，新增 `MemoryMapAddressSetViewNativeTest.java:114`（XML 1/0/0/0），闭合。D6-a `getKey` 调用顺序/缓存副作用：**仍开**，需 append-only 新导出（如 `gn_addr_map_stats` 计数）或 Java 侧取证，方案见 CONTRACT §1.1，归接口 owner | `ls1/d6d7-debt/CONTRACT.md` |
| D7 残余 | D7-a 写非跨节点原子（失败 -13）、D7-b 旧记录 refs 延至 detach/reload 释放：补证闭合，`native/ghidra-native/tests/mem_file_bytes_layered_no_jvm.rs:677/:745`，11 passed | `ls1/d6d7-debt/CONTRACT.md` |

### 二、落字位置

- `ls1/CONTRACT.md` §4.3（新增）、§4.2（指针）；`docs/programdb/STAGE-INDEX.md`；`l2-slice-memory-design.md` §11.11；本条。

### 三、现状（落字时）

- 台账回填后统一提交；不翻开关默认、不改 `.gbf` 布局、无 ABI 变更。
- 仍开：C2 604（待 owner 裁决 + 后续 C2h+ 单元）、事件 11/14/O7（归后续片）、D6-a（需新导出或裁定）。

### 四、不动的东西

- 不改 `.gbf`/`.prp` 布局；不翻开关默认；不把 Java oracle 当开关开时的产品能力；不推翻 DA176/DA186/DA187/DA188/DA189。

## DA191 LS-1 残余债务 owner 裁决：先做 C2h、D6-a 登记接口终态残余、D5 11/14/O7 维持归后续片（2026-12-16）

### 一、裁决表

| 项 | owner 裁决 | 在本轮的含义 |
|---|---|---|
| C2 604 未豁免 | **先做 C2h（镜像编组下沉内核）** | `MemoryBlockDB.pushNativeFileBytesChains`(16)+`pushNativeMappedSubs`(11)+`pushNativeProjectionKeys`(5) 下沉内核按已有 V3 行/chain_id 自解；预期 604→572；无新导出、不 bump ABI、仅 switch-on 镜像路径可达、开关关逐字节不变。C2 其余桶（NativeMemoryView 214 工具规则修订、壳内 B 85、C 25、AdapterV3 schema 常量 21+字段 7、查询新导出、stale 清理）本轮不动，留待后续评审。 |
| D6-a `getKey` 调用顺序/缓存副作用 | **登记为接口终态残余（不改 ABI）** | 现有 ABI 无可观察量，不新增导出（`gn_addr_map_stats` 等不采用）；登记后本项关闭。 |
| D5 事件 11/14/O7 | **确认按 DA186 Q3=b 归后续片** | 事件 11 归 addBlock 内核路径片、14 归事件模型片、O7 归分析调度/内置分析器片；本轮只留登记与方案，不开工。 |

### 二、落字位置

- `ls1/CONTRACT.md` §4.3「仍开」；本条。

### 三、现状（落字时）

- DA190 已提交 `7787414b2e`/`da543e1409`；C2h 待实施（默认模型子代理实施、lead 复核后提交）。
- 不动的东西：不改豁免表/门禁规则；不 bump ABI；不翻开关默认；不推翻 DA176/DA186/DA187/DA188/DA189/DA190。

## DA192 LS-1 C2h 可行性退回与 owner 改判：允许 additive 新导出做方案 A（FileBytes 16 + mapped 11，604→577），投影 5 条留壳后续单独立项（2026-12-16）

### 一、调查结论（`docs/programdb/evidence/rust-core/c2/C2h/CONTRACT.md`，lead 已复核）

- DA191 的"无新导出、内核自解 32 条→572"不可实施：三方法所需数据所有权都在 Java——FileBytes 层链映射与层长只在 File Bytes 表两个 BinaryCodedField 列（`FileBytesAdapterV0.java` `V0_BUF_IDS_COL=3`/`V0_LAYERED_BUF_IDS_COL=4`，`FileBytes.java:60-73`），`GnMemSub` 只有原始链 id（kind 4/6），内核链/缓冲管理器无 shadow/layered 概念（`ChainedBuffer.java:180-192` shadow 链由 Java 拥有），mem store 无表句柄（唯一行入口 `mem_struct.rs:2071 gn_mem_rebuild_from_tables(bm, blocks_table, subs_table, out_blocks)` 由 Java 传句柄）；mapped 源地址/scheme 只在 V3 子行 data1=scheme/data2=地址图编码 key（`MemoryMapDBAdapterV3.java:320-341`），不经过 `GnMemSub`，且 mapped 产品创建被 `MemoryMapDB.isMappedOracleForTests()` 守卫（L325-328，switch-on 下仅旧库或 oracle 测试可达）；投影 key 来自 `AddressMapDB.getKey(...,true)`，地址图是独立句柄族 0x01、不可变快照（`ffi_address_map.rs:2-9/30/46-58`），`create=true` 可能写 ADDRESS MAP 表并 reload，`MemStore.span_keys` 文档明示内核 "never derives a key"（`ffi_mem.rs:323-330`）。
- 实测门禁仍 `total=824 exempted=220 unexempted=604`（`C2h/logs/thin-shell-baseline.log`）；目标 32 条 = R1×11/R2×5/R3×16；无代码改动。

### 二、owner 裁决（2026-12-16）

| 项 | 裁决 |
|---|---|
| C2h 路径 | **允许 additive 新导出，做方案 A**：新导出把 blocks/subs/file_bytes 表句柄与地址图快照句柄绑定到 bm 的 mem store；内核加 File Bytes 行编组（BinaryCodedField int[]）、V3 子行按块读取、地址图 decode；**不改既有结构/既有导出签名、不 bump `GN_ABI_VERSION`**（append-only 惯例）；消减 FileBytes 16 + mapped 11 → **604→577**。工作树/产品仅 switch-on 路径。 |
| mapped 11 条 | 纳入本轮（同方案 A），注明 switch-on 下仅旧库/oracle 测试可达。 |
| 投影 5 条（`pushNativeProjectionKeys`） | **留在壳内、登记**；后续单独立「地址图 key 创建/持久化下沉」单元（A3），不并入 C2h。 |

### 三、落字位置

- 本条；`ls1/CONTRACT.md` §4.3 仍开行；`STAGE-INDEX.md`；`l2-slice-memory-design.md` §11.11；证据 `docs/programdb/evidence/rust-core/c2/C2h/CONTRACT.md`。

### 四、不动的东西

- 不改豁免表/门禁规则；不改既有结构/导出签名；不 bump ABI 版本（仅 additive 追加导出并更新头文件声明）；不翻开关默认；不推翻 DA176/DA186/DA187/DA188/DA189/DA190/DA191；投影 5 条本轮不消减。

## DA193 LS-1 C2h 实施验收：additive `gn_mem_bind_sources` 落地，604→577，投影 5 条留 A3（2026-12-17）

### 一、实施结果（lead 复核，证据 `docs/programdb/evidence/rust-core/c2/C2h/CONTRACT.md`）

- 新导出 `gn_mem_bind_sources(bm, subs_root, file_bytes_root, addr_blob, addr_blob_len, space_ids, space_ids_len, special_ids, special_ids_len)`；头文件仅追加声明，既有导出/结构体零改动，`GN_ABI_VERSION` 未 bump（`check-header-exports.ps1`：`declarations=307 exports=307 RESULT PASS`）；`NativeMemoryView.java` 未改。
- 绑定形态偏差（相对 DA192 文字）：不绑 Java 表句柄/地址图句柄，改为**表根 buffer id + AMAP v1 快照字节 + rank→spaceId 数组 + 7 个 specialId**。原因：native-mem 初始化默认不开 Java 表引擎（`NativeTableStorage.tryOpen` 需 `ghidra.db.nativeTable.enabled` 等），测试默认不启用 `NativeAddressMap`；根 id + 快照在 Java 表后端与原生表后端都可用。lead 复核接受，仍为纯追加 ABI。
- 内核（`native/ghidra-native/src/db/ffi_mem.rs`）：`MemStore.sources: Option<MemSources>`、`image_epoch`/`next_image_epoch`；`put_image` 提交镜像后若含 FileBytes 或 mapped 子块且已绑定源，自行派生 `file_bytes_chains`/`mapped`（读 V3 子表 schema `[3,0,3,3,2,3]` v3、File Bytes 表 `[4,3,3,5,5]` v0；按 `parent_id` 过滤；BinaryCodedField int[] 解码；AMAP decode；epoch 校验防回填已替换镜像）。unbound/表失效/行不可解时退回旧「无记录」语义（读原始链、FileBytes 写 -12、mapped resolve -20），不伪造。
- Java：`MemoryBlockDB.java` 删除 `pushNativeFileBytesChains`/`pushNativeMappedSubs` 两方法及两处调用；`pushNativeImage` 在 attach/reload 前调用 `NativeImageSources.bind(this, mgr)`；保留 `pushNativeProjectionKeys` 与 attach/reload 外壳。新增 `Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/mem/NativeImageSources.java`、`Ghidra/Framework/DB/src/main/java/db/NativeMemBindings.java`（FFM 绑定，DLL/符号缺失返回 false）；访问器：`Table.getRootBufferIdForNative()`、`AddressMapDB.nativeSnapshotForMem()/nativeSpaceIdsForMem()/nativeSpecialIdsForMem()`、`MemoryMapDB.getMemoryMapAdapterForNativeSources()/getFileBytesAdapterForNativeSources()`、`MemoryMapDBAdapter.nativeSubBlockTableRoot()`、`FileBytesAdapter.getNativeTableRoot()`。
- 新增测试：`native/ghidra-native/tests/mem_c2h_derived_no_jvm.rs`（2 测：FileBytes 层链派生、mapped 记录派生；先钉 unbound 写 -12/解析 -20 再断言绑定后生效）。

### 二、lead 复核读数

- 门禁（脚本/豁免表未改）：`SUMMARY total=797 exempted=220 unexempted=577 files=5 registerEntries=10 staleEntries=0`；BY_RULE `R1=286 R2=87 R3=104 R4=44 R5=48 R7=228`；BY_FILE Oracle 33 / MemoryBlockDB 193 / MemoryMapDB 311 / AdapterV3 46 / NativeMemoryView 214；`RESULT FAIL`（C2 基线本为 FAIL；604→577，-27 = FileBytes 16 + mapped 11）。投影 5 条保留。
- Java XML 四元组（tests/failures/errors/skipped）：FileBytesWritePathTest 7/0/0/0、MemoryBlockNativeReadTest 14/0/0/0、MemoryMapStructureNativeTest 6/0/0/0、db.NativeMemoryViewTest 14/0/0/0、MemoryEventDispatchNativeTest 7/0/0/0、MappedBlockExplicitFailureTest 5/0/0/0、MemBlockDBTest 37/0/0/0（合计 90）。
- Cargo：`--lib` 641 passed/0 failed；`mem_c2h_derived_no_jvm` 2 passed；`cargo fmt --check` exit 0；header check PASS。

### 三、遗留 / 不动

- 投影 5 条留壳（A3 后续单独立项）；C2 未豁免余 577（其余桶待后续评审）；D6-a 登记终态；D5 事件归后续片。不改豁免表/门禁规则/开关默认；不推翻 DA176–DA192。风险：绑定仅在 `pushNativeImage` 刷新，表根变化而未 push 镜像时可能滞后（C2h CONTRACT §6）。

## DA194 LS-1 C10 实施：三个测试旁路降为包内可见，门禁新增 R8（2026-12-17）

### 一、决定

- `Table.setRebuildOracleForTests`、`MemoryMapDB.setMappedOracleForTests`、`MemoryMapDB.setStructureOracleForTests` 去掉 `public`，改为包内可见并注 `test-tree only`（C10）。产品 `src/main` 调用点为零；原先跨包的测试调用（`sarif.MemoryMapSarifTest`、`ghidra.app.plugin.core.memory.*`、`ghidra.program.database.map.*`）删掉这些调用（C8 起 mapped 创建不再需要测试位）。
- 新增测试 `db/RebuildOracleVisibilityTest`、`mem/MemoryOracleVisibilityTest`：`getDeclaredMethod` 存在且非 public/protected/private，`getMethod` 抛 `NoSuchMethodException`。
- 门禁新增 R8：`public static void set\w*Oracle|public void setStructureOracle` 命中即 FAIL，且**不参与豁免匹配**（`ExemptionId` 永不赋值）；`db.Table` 进入扫描集合的「R8-only」部分，防止钩子以 public 形态回潮。

### 二、残余风险（登记，不修）

- 反射 `setAccessible(true)` 仍可绕过包内可见性；本裁决只保证**源码级不可达**。

### 三、落字位置

- 本条；`design/t1-target-spec.md` §9.2.3；`tools/check-thin-shell.ps1`（R8 + `$R8OnlySources`）；`tools/thin-shell-exemptions.md`。

### 四、不动的东西

- 不改业务逻辑、不改 ABI、不改 `.gbf` 布局；不翻任何开关默认；不改既有测试断言语义（仅删去不再需要的测试位调用）。

## DA195 LS-1 C8 实施：mapped 子块创建恢复为产品路径（与上游逐字节对齐）（2026-12-17）

### 一、决定

- 删除 `MemoryMapDBAdapterV3.createBlock`/`createMappedBlock` 两处 `!MemoryMapDB.isMappedOracleForTests()` 守卫；`createBlock` 恢复上游的 `createBitMappedBlock`/`createByteMappedBlock` 委托，`createMappedBlock` 恢复 `updateAddressMapForAllAddresses(startAddress, length)`。两段与上游 `MemoryMapDBAdapterV3.java` 逐行比对（去注释后）一致。
- `mappedOracleForTests` 不再控制创建，只保留「强制 Java 读」含义（C7 后写 Java 路径已删，故写作语义随之收敛为读）。
- 行写保持 Java 原样：`createBlockRecord` → `createSubBlockRecord` → `memBlockTable.putRecord`；该行写登记为 A02（§9.2.1），终态 `gn_mem_struct_add_block`，后续单元 **C11**。
- 验证口径：`check-l1-mem-mapped-zero.ps1 -EvidenceJson <mapped 语料> -CrossCheck <对拍>` 正向默认跑法 PASS（`docs/programdb/evidence/rust-core/ls1/C5e/gate/mapped-gate-positive-c8.json`）。

### 二、镜像绑定复核

- `pushNativeImage` 在 `view.attach/reload`（即 `put_image`）之前调用 `NativeImageSources.bind(this, mgr)`（`MemoryBlockDB.java`），因此新建 mapped 块的首个镜像推送即是一次「创建后刷新」，无需额外 refresh。
- 内核在 `put_image` 提交镜像后自派生 mapped 记录（C2h/DA193），源地址无块时解析给 `-23`（mapped overflow），块缺失给 `-13`（unavailable）：`MappedBlockExplicitFailureTest` 按 -13/-23 断言且不计 served。

### 三、落字位置

- 本条；`design/t1-target-spec.md` §9.2.1（A02）/§9.2.3；`evidence/rust-core/ls1/C5e/gate/`；`MemoryMapDBAdapterV3.java`。

### 四、不动的东西

- 无 ABI 变更、无 `.gbf` 布局变更；不改其它创建/克隆路径的时序与拟合检查；不删除 `mappedOracleForTests`（C10 已降包内可见）。

## DA196 LS-1 C7 实施：产品默认原生，删除 switch-on Java 回退（2026-12-17）

### 一、决定

- 先补显式失败：`MemoryMapDB` 构造与 `init` 末尾 `requireNativeMemRuntime()`；`manager==0 || view==null` 抛 `UnsupportedOperationException("T1: native memory runtime unavailable ...")`。
- 再删回退：`getBlockDB` 删除 `USE_JAVA`/Java 二分查找（`resolveBlockNative` 只给 HIT/MISS/INCONSISTENT，索引缺失抛 `IllegalStateException`）；`MemoryMapDB.getBytes/setBytes` 删除 `isMappedOracleForTests` 与 setup-only 回退，参数窗口错误改在 proxy 内用同型 NPE/`IndexOutOfBoundsException` 检查；`MemoryBlockDB.readNative` 的 push 失败改抛；`canRouteToNative` 删除「无链窗计 `getFileBytesSkipped` 后留 Java」分支，改显式 `IllegalStateException`。
- 结构：`tryNativeStructure` → `runStructure(op)`（void，成功返回/失败抛），`MemoryBlockDB` 五个结构入口同步为 void；`MemoryMapDB.structureOracle`/`requireStructureOracle`/`setStructureOracleForTests`/`StructureOracle` 删除。
- Java 语义迁测试树：`JavaMemBlockStructureOracle` 移到 `src/test/java/ghidra/program/database/mem/`；`getBytesJava`/`setBytesJava`/`putByteJava`/`putBytesJava` 迁入测试树 `JavaMemoryWalk`。
- 开关退休：删除 `sampleNativeMemSwitch`、`nativeMemSwitchText/On`、`nativeMemEnabled` 实例字段；常量名 `NATIVE_MEM_PROPERTY` 保留，显式 `false` 构造期抛 `UnsupportedOperationException("T1: compatibility mode removed ...")`。
- 豁免：删除 C2-01/02/03/04/05/10，`staleEntries=0`；其余未豁免命中进入 C9 棘轮基线。

### 二、证据

- 产品源码 `getBytesJava|setBytesJava|tryNativeStructure|getBlockDBNative|putByteJava|putBytesJava|nativeMemEnabled|JavaMemBlockStructureOracle` = 0（`-Mode ScopeA` 的 `unexempted_A=0`）。
- `getMemFallbackWarnings()` 与 `getFileBytesSkipped()` 不再有自增点（恒 0），两者保留为证据采样接口。

### 三、未决 / 遗留

- 建块行写仍由 Java（A02，§9.2.1，后续 C11）。
- 本沙箱无 JDK/Gradle 发行版可达条件，Java 测试未在此环境执行；`cargo test` 因缺 `cc` 链接器无法运行（见交接报告「未覆盖项」）。

## DA197 LS-1 C9 实施：双层门禁 + CI（2026-12-17）

### 一、决定

- 扫描集合目录级：`mem/**/*.java`（23 个）+ 3 个 DB 桥类（`NativeMemoryView`、`NativeMemBindings`、`NativeEventDispatcher`）+ `db.Table`（仅 R8/Scope-A）；未分类新文件直接 FAIL（`ROLE` 命中不可豁免）。
- 角色：proxy / marshalling / value / evidence / l0-guard。marshalling 放行 R1/R2/R5（GN_* 错误码、wire 偏移、纯编组循环、句柄代际字段）；value 放行 `equals/hashCode/compare` 分支与其字段。
- 双层：Scope-A 符号白名单恒 0（`getBytesJava`、`setBytesJava`、`tryNativeStructure`、`getBlockDBNative`、`putByteJava`、`putBytesJava`、`nativeMemEnabled`、`requireStructureOracle`、`JavaMemBlockStructureOracle`）；Scope-B 棘轮 `-Mode Ratchet -Baseline docs/programdb/tools/thin-shell-baseline.json`（新键/同键增长/条目失效均 FAIL）。
- 新增 `docs/programdb/tools/thin-shell-baseline.json`（517 键 / 842 命中，含 `terminal` 与 `releaseCondition`）；`thin-shell-exemptions.md` 只留 C2-06..09。
- 新增 `.github/workflows/thin-shell-gate.yml`：`cargo fmt --check` → `cargo test --offline --lib` → `check-header-exports.ps1` → `check-thin-shell.ps1 -Mode ScopeA` → `-Mode Ratchet` → C10 R8 grep；文件头注明需设为 required check。
- 跨平台路径：`Join-Path '..\..\..'` 与默认扫描路径改正斜杠，避免 Linux 下扫描集合为空导致假 PASS（现以「扫描集合为空即 `throw`」兜底）。

### 二、实测

- `ScopeA`：`unexempted_A=0`，exit 0。
- `Ratchet`：`new=0 grown=0 stale=0 unexempted=842 baseline=517`，exit 0。
- 合成用例：临时插入语义 `if` → `new=1`、exit 1；删除后 exit 0；新增未分类 `ZzProbe.java` → `[ROLE]` + exit 1。

### 三、不动的东西

- 不改 R1–R7 的判定规则与 `t1-target-spec.md` §4.5 口径；不改业务代码；基线只能收缩（棘轮）。

## DA-待定-m5 M5 登记：C9 门禁收口（2026-12-17）

> 分支内编号（按「新增条目规则」：master 发号，分支用 `DA-待定-<片>`；合入时统一发号）。本条登记 `M5` 这个编号本身，不新造其他编号。

### 一、背景

C9 双层门禁在 DA197 已落地脚本与 CI 文件，但三件事未收口：① 角色表只认 M2/M3/M4 之前的文件，`mem/**` 新增的 9 个 Base/Wire/Handle 会判 `unclassified` 硬失败；② 棘轮基线生成于 Mode B 切换之前，`new=257 / stale=213`；③ CI 不跑生成物重跑 diff，也不跑 Java mem 回归。owner 裁定 `M5 = C9 门禁收口`，并按现有编号规则登记。

### 二、决定

- **定义**：`M5` = C9 门禁收口（Mode B 迁移里程碑，见 `STAGE-INDEX.md` §2；**不与 `LS-1-M1/M2/M3` 片内阶段互替**）。范围＝角色表与棘轮基线、proxygen `--check`（`t1-target-spec.md` §4.6 第 3 条「重跑生成器 diff 为空」）、`thin-shell-gate.yml` 的 required 与 Java mem 回归。
- **入口**：C1–C10 已落地（DA194–DA197）；`check-thin-shell.ps1` / `thin-shell-baseline.json` / `thin-shell-gate.yml` 在库；M2–M4 的 Mode B 产品切换完成。
- **出口**：Scope-A=0；Scope-B `new=0 grown=0 stale=0`（`-RefreshBaseline` 重生成后）；`unclassified=0`；合成红绿各一组 exit 1 → 0；proxygen `--check` 两次一致且 `--verify-classes` `drift=0`；Java mem 21 类 147/0；`thin-shell-gate` 与 `mem-regression` 设为 required。
- **与 C11 的关系**：M5 只收口门禁，**不替代 C11**；A02 建块行写（终态 `gn_mem_struct_add_block`，§9.2.1 登记）仍归 C11，本里程碑不改其登记、范围与终态。

### 三、实施

1. `check-thin-shell.ps1` 角色表补 9 个文件：三个 `*Base`＝`l0-guard`（承接原壳语义体），三个 `*Wire`/三个 `*Handle`＝`marshalling`（只转交/句柄记账）。
2. 新增 `-RefreshBaseline`（含 `-BaselineOwner`/`-BaselineReason`）：仅 `-Mode Ratchet` 可用；存在 Scope-A 命中、未分类文件或 R8 时拒绝重生成；旧条目按 `file|owner|rule` 保留 `terminal`/`releaseCondition`。
3. 用 `-RefreshBaseline` 重生成基线：517 → **561** 键，`note` 记录 owner 与增量原因。
4. `.github/workflows/thin-shell-gate.yml`：`thin-shell-gate` 增加 JDK 25 + 编译 + proxygen `--check`；新增 `mem-regression` job（构建 Rust 内核 → LS-1 harness 路径 → `:SoftwareModeling:test` → 断言 147/0/0/0）。

### 四、证据（实跑）

- 改动前：ScopeA exit 1（`unclassified=9`）；Ratchet exit 1（`new=257 grown=0 stale=213`，baseline 517）。
- 改动后：ScopeA exit 0；Ratchet exit 0（`new=0 grown=0 stale=0`，baseline 561，`unclassified=0`，`r8=0`，`files=36`）。
- 合成：未分类文件 exit 1 → 删除 exit 0；语义分支 exit 1（`[new] MemoryMapDBAdapterV3Base.java|syntheticProbe|R1`）→ 还原 exit 0。
- proxygen：`--check` ×2 均 `determinism=identical drift=0`；`--verify-classes` `entries=26 members=524 drift=0`。
- 详细命令与输出：`docs/programdb/evidence/rust-core/m5/CONTRACT.md`。

### 五、未决

- GitHub 分支保护的 required 勾选与 CI 实跑：仓内无法设置，需在 Settings → Branches → protection rules 勾选 `thin-shell-gate` 与 `mem-regression`。
- `mem-regression` 首次上线需观察网络依赖（`fetchDependencies`）与耗时；`cargo build --release` 失败即红，不用 assume 跳过兜底。

---

## DA198 `DA194` 重号处置：保留 C10=DA194，T3 路线改号 DA198（2026-12-17）

### 一、决定

- `DA194` 已被 LS-1 C10 实施占用并在 `decision-log.md:178`、本条分片 DA194 条、契约 §10.6 不变量 7 登记；T3 路线（现在 D、解冻 C、否决 A）改用 **DA198**。
- T3 设计文档（`design/t1-s1-generative-proxy-design.md`、`design/t1-s1-proxy-predev-ruling.md`）中的 `DA194` 全部改为 `DA198`，并在首次出现处注「原 DA194 因与 C10 重号改号，引用不变」。
- `rust-core-boundary-contract.md` 的 T3 注记若仍有 `DA194` 同步改 `DA198`；master 该注已不在，无需改。
- `tools/proxygen/verify/AbiVerifier.java:9/28` 的注释仍写 `DA194`；该文件是工具源码，本轮只改 docs，**不改**，登记为注释口径残余（解除条件=下次 proxygen 变更同步）。

### 二、证据

- 重号事实：master `decision-log.md:178`（C10）与工作区分支 `decision-log-da153-slices.md:587`、T3 设计文档多行（T3）。
- 保留 C10 的理由：权威索引、契约 §10.6、target-spec §9.2.3、STAGE-INDEX 均已按 `DA194=C10` 落字；改 C10 会牵动四处已生效引用。

### 三、未决

- `AbiVerifier.java` 注释与门禁脚本无关，但属工具源码；本轮不动，列入残余表。

---

## DA199 LS-1 多字节读/搜索迁 Rust：复用 `gn_mem_get_bytes_at` + 新增 append-only 搜索游标/多字节导出（2026-12-17）

### 一、决定

- `MemoryMapDBBase` 的 `findBytes`（两个重载）、`match`、`getShorts/getInts/getLongs`（含显式端序重载）**迁 Rust**，不登记「终态留 Java」。C2 A 桶 33 条（`findBytes` 12、`match` 9、多字节 12）。
- 复用 `gn_mem_get_bytes_at` 取字节；新增 append-only 导出 `gn_mem_search_open/step/close`（预算步进、`out_skipped` 供 `TaskMonitor` 进度、游标绑定线程）与 `gn_mem_get_multibyte`（宽度 2/4/8、`big_endian` 由壳传入、内核组装、短读不补零）。按 DA192 先例只追加、不改既有结构/签名、不 bump `GN_ABI_VERSION`。
- 端序语义：内核不持有语言状态；壳按重载传 `big_endian`（默认 `defaultEndian`，显式重载传 `isBigEndian`）；小端低字节在前、大端高字节在前；符号扩展仍由 Java 拆箱。
- **硬阻断 H1**：`t1-target-spec.md` §4.5 禁止 proxy 体循环，而搜索取消需在步进边界检查 `TaskMonitor`。裁定：C9 角色表新增 `cursor-driver`（仅允许 `step`+`monitor` 的单层预算循环，禁语义分支/`db.*`/常量）。因本轮不改门禁脚本，该角色修订列为 DA199 落地前置；不解决则新代码被 R2 判红。
- 本轮**只裁不做**：未实现、未改产品代码；登记修复单元 `MEM-SEARCH-1`（owner=LS-1 C2 A 桶 + native mem FFI，终态=Rust，解除=导出落地 + Java 体=0 + 对拍/门禁通过）。

### 二、证据

- `mem/MemoryMapDBBase.java:1731/1778/1864/2122/2189`；`mem/MemoryMapDBWire.java:83/167/195/239`；`include/ghidra_native_db.h:2200` `gn_mem_get_bytes_at`。
- 债务计数：`evidence/rust-core/c2/C2-debt/CONTRACT.md` §3.1。
- 完整方案、测试与残余风险：`design/t1-ls1-closeout-spec.md` §9.1；契约 §10.6 第 10 条。

### 三、未决

- `cursor-driver` 角色需 C9 脚本/基线修订（owner 签字），本轮未改。
- `pattern_len` 上限、大语料搜索性能、取消粒度未测。

---

## DA200 LS-1 线程模型写死：同步调用方 Java 线程、无 Rust worker、FFM 无 JNI（2026-12-17）

### 一、决定

1. 所有 `gn_*` 同步运行在**调用方 Java 线程**，downcall 返回即完成；**T1 不引入 Rust worker/线程池/异步队列**。
2. **无 JNI attach/detach**：本工程用 FFM downcall（`NativeBufferMgrBackend.java` 的 `Linker`/`SymbolLookup`），全仓无 `AttachCurrentThread`；`gn_last_error` 为 Rust `thread_local!`，返回值与错误须同线程读取。
3. native handle 非线程安全；同一 `DBHandle`/manager/view 同一时刻只允许一个线程使用，跨线程共享由 Java 锁串行化（`DBHandle` synchronized）；L0 per-handle `Arc<Mutex<_>>` 只保证排队不损坏（DA35）。
4. 锁序 Java→native 单向；T1 无 Rust→Java 回调；事件由 `dispatchNativeEvents` 轮询；`TaskMonitor` 只在壳驱动批/步边界检查。
5. 事务单活、同线程重入；搜索游标与 `close/free` 绑定线程，不得在 cleaner/finalizer 线程调用 native。
6. native panic 必须在 FFI 边界 catch 成错误码，不跨语言 unwind。

### 二、证据

- `db/buffers/NativeBufferMgrBackend.java:26-35/59/183-197`；`native/ghidra-native/src/lib.rs:75`；`db/DBHandle.java:480/507`；`btree/cursor.rs:6-7`；DA35。
- 原 `t1-target-spec.md` §9.2 第 7 项（JNI 表述）与实现（FFM）不符，本条据实写死。

### 三、未决

- T2 若引入 Rust 线程/内嵌 JVM，须另立线程模型；本条只覆盖 T1。
- 虚拟线程用于 DB 事务会因 FFM pinning 退化，调用点需禁用（登记，不在本轮改代码）。

---

## DA201 `DBIndexedTableTest` 22/24 定性：Binary indexed key `0x35` 不支持，登记 DBK-1（2026-12-17）

### 一、决定

- 22/24 失败统一为 `gn_table_open failed: error -4: unsupported key type`；`-4=GN_E_ILLEGAL_ARG`，抛出点 `native/ghidra-native/src/db/btree/fieldkey.rs:93-121` `key_shape`。
- **具体键类型**：`IndexField` 键字节 = `(primary<<4)|indexed`；测试主键 `LongField=3`，`ALL_TYPES`/`SINGLE_BINARY` 索引 `BinaryField=5` ⇒ **`0x35`（53）**。`key_shape` 接受 `STRING(4)` 与 `{0,1,2,3,6,7}`，不接受 `BINARY_OBJ(5)`。
- **失败面**：使用 `DBTestUtils.ALL_TYPES` 与 `SINGLE_BINARY` 的 22 例（迭代器、findRecords、update/delete、consistency）；D8 前后失败集合逐例一致，D8 零新增失败。
- **裁定**：登记修复单元 **DBK-1**（owner=native field-key；终态=`key_shape` 返回 `Var{pk_len:Some(8)}` 且 Var-key family 支持二进制键；解除=`DBIndexedTableTest` 24/24 绿 + 新红绿用例）。**不声称已修、不阻断 LS-1**（LS-1 内存三表为长键）。

### 二、证据

- `evidence/rust-core/ls1/d8/CONTRACT.md` §3/§5；`post-d8-dbindexedtable-failing-cases.txt`（22 例名单）；`baseline-dbindexedtabletest-quadruple.txt`（tests=24 failures=22）。
- `db/Field.java:93/559-567`；`db/IndexField.java:270-280`；`fieldkey.rs:75-121`。

### 三、未决

- 两例通过原因（`testEmptyLongKeyIterator`/`testRecordIteratorExtents`）未逐例核对，标「无法确认」。
- BinaryField 的 null/空值/长度前缀与 Var-key 二进制比较边界需在 DBK-1 内先红后绿。

---

## DA202 LS-1 C2 剩余 577 与 owner 6 项处置：接受为登记债务（2026-12-17）

### 一、决定

- **读数**：C2h 后 `total=797 exempted=220 unexempted=577`（DA193）。**无法确认**：未重新分桶，577 的 A/B/C 构成未复核；604 的 A280/B299/C25 仅作历史对照。
- **owner 6 项处置**（详见收口单 §9.4）：①NativeMemoryView 214→工具规则修订（`marshalling-tool` 允许集）；②壳内 B 85→随宿主消减；③开关/测试注入 25→C7 后重基线，阻断「零债务」声明；④`findBytes/match/多字节`新导出→批准（DA199）；⑤AdapterV3 schema 常量 21+字段 7→归 C11/A02；⑥stale 清理→流程项，owner 签字。
- **真正的阻断项**：#4 的 ABI 授权（已由 DA199 解除）；#1/#3 门禁口径未校准（阻断「零债务」可信度）；A 桶剩余语义必须登记到 C2i–C2m（结构/建块、查询与字节序、读路由、写侧余项、开关终态）或 C11/A3，**无登记项才是阻断**。
- **收口判定**：`LS-1` 可作为**片收口**关闭；不得宣称「T1 内存域语义已全部在 Rust」。若 owner 要求语义一次性到位，则 LS-1 保持开放至 DA199、DBK-1、C2i–C2m 完成。

### 二、证据

- `evidence/rust-core/c2/C2-debt/CONTRACT.md` §2/§7；`evidence/rust-core/ls1/CONTRACT.md` §4.3（DA193）；`design/t1-ls1-closeout-spec.md` §9.4/§10。
- master 静态核验：C7 开关退休、C8 守卫删除、C9 资产/基线在库、D2/C4 与 A11/C5 导出在库（收口单 §3.1）。

### 三、未决

- C7 后 C2 重分桶、M5 GitHub required 勾选、门禁实跑（本沙箱无 `pwsh`/JDK25/Gradle）均未执行/无法确认。

---

## DA203 C11/A02 建块行写：行/子块归内核，`Address Map` base 行创建留壳（2026-12-18，重建版）

> **重建说明**：本条目在沙箱回滚后按对话记录重建（见 DA205 §四）。语义与 2026-12-18 首版一致。

### 一、决定

- **不改** `gn_mem_struct_add_block` 的签名，**不新增** `space_name` 参数；ABI 头 append-only、`GN_ABI_VERSION` 不 bump。
- **归内核**：`Memory Blocks` 行与 `Sub Memory Blocks` 行由 `gn_mem_struct_add_block` 创建（sub 的 `parent_id` 重写为最终块键、键分配、事件 11、地址集投影、失败回滚）。
- **留壳**：`Address Map` 的 **base 行创建**仍由壳侧 `updateAddressMapForAllAddresses`（`MemoryMapDBAdapterV3Base`）在调用内核**之前**完成；内核只校验 base 已存在，缺 base 显式 `-4`，**不新写 base 行**。
- **理由**：base 行体需要 `Space Name`（`AddressMapAdapterV1.SCHEMA`），内核 `addr_map` 快照只给 rank/type/offset；且地址键→记录键算术按 DA123 / 清单第 9 项仍归 Java。
- **性质**：登记残项，不阻塞 LS-2；解除条件＝地址键创建/持久化整体下沉（A3）。（2026-12-18 订正：本条“不改签名/不 bump ABI”表述已被 DA208/DA209 取代；C11 12 参改造暂缓。）

### 二、追加残项：`createBlockBody` 的 adopt-existing-sub-row 语义留 Java

- 决定：`createBlockBody` 中「把**已存在**的 sub 行改 `parent_id`/`start_offset`、键不变」的 adopt 语义继续留 Java，不切内核。
- 理由：冻结导出只写**全新** sub 行（遇已存在 sub key 直接拒绝），无法表达同键原地改父；为它扩参会把拆块时的 sub 行迁移决策倒灌进 ABI，且该路径不产生新块。
- 影响：被拆分块的原有 sub 行仍由 Java `table.putRecord` 更新；内核路径只覆盖新建块；拆块不发 `BLOCK_ADDED`，事件面不受影响。
- 性质：登记残项，不阻塞 LS-2；解除条件＝内核提供 sub 行同键改父/改偏移的更新导出（或拆块路径整体下沉）。

### 三、证据

- 内核实现：`native/ghidra-native/src/db/mem_struct.rs`；头声明 `include/ghidra_native_db.h` 尾部。
- 拒绝路径用例：`tests/c11_add_block_no_jvm.rs::c11_add_block_refuses_a_range_that_needs_a_new_base`。
- 契约/清单：`inventory/2026-12-14-ls2-listing.md` 第 9 项；`design/t1-target-spec.md` §9.2.1 A02。

### 四、未决

- 壳侧 base 行创建与内核行写不在同一事务边界，仅由调用顺序约束（先 base、后内核）。
- base 行体逐字节对拍未做，仅有形状与键范围断言。

---

## DA204 LS-2b 三缺陷登记：文本差分起点、历史删除键型、历史全量键型存疑（2026-12-18，重建版）

### 一、决定

W3 单测发现的三处产品缺陷**只登记、本轮不修**，全部归 `LS-2b`（`Comment History`），**不阻塞 LS-2**。

| # | 位置 | 缺陷 | 影响 | 解除条件 |
|---|---|---|---|---|
| 1 | `code/StringDiffUtils.java:174-179` | `createDelete` 循环里 `start = line.start;` 每轮覆盖，多行删除用**末行**起点而非首行 | 删除组首行文本被保留/重复；CRLF→LF 归一同样多一行 | 起点取首个被删行；`StringDiffTest#testRoundTrip_MultiLineReorder`/`#testRoundTrip_CrlfToLf` 由 `@Ignore` 转绿 |
| 2 | `code/CommentHistoryAdapterV0.java:95-97` | `deleteRecords` 走 `AddressRecordDeleter` 的**主键**区间删除，而本表主键是行号、地址在 0 列（+索引） | 清代码单元删不掉历史，可能误删范围外行 | 改按地址索引列删除；`CommentHistoryAdapterTest#testDeleteRecordsByAddressRange` 转绿 |
| 3 | `code/CommentHistoryAdapterV0.java:86` | `getAllRecords` 用 `AddressKeyRecordIterator` 遍历行号主键表，键型不匹配；升级路径依赖它 | 行为取决于 `AddressMapDB.getKeyRanges` 首段是否从 0 开始，未能实测 | native 运行时下取证后改键型；`CommentHistoryAdapterTest#testGetAllRecordsReturnsRows` 转绿 |

- **测试口径**：W3 单测 `70/0/0/18`，18 skip 全部为 `Assume` 跳过（沙箱无 native runtime），非失败、非覆盖通过。

### 二、证据

- `Ghidra/Framework/SoftwareModeling/src/test/java/ghidra/program/database/code/StringDiffTest.java`（2 个 `@Ignore`）、`CommentHistoryAdapterTest.java`（2 个 `@Ignore` + 7 个 `Assume`）。

### 三、未决

- 缺陷 2/3 的真实影响面无证据（需 native 运行时或真库 oracle）。

---

## DA205 LS-2 code 表范围收口 + 沙箱回滚与重建（2026-12-18）

### 一、决定

- **LS-2 的 code 表范围判定完成**：`Comments` / `Comment History` / `Instructions` / `Protos` / `Data` 五表 + 历史表的行编解码、迭代/归并导出、事件事实面均已落地并有证据；本片不再扩表。
- 全量 `:DB:test` 仍有 **46 条既有失败**，**登记为残项，不阻塞 LS-2，本轮不修**：

| 失败类 | 条数 | 归属 |
|---|---|---|
| `DBFixedKeyIndexedTableTest` | 22 | 表引擎（固定键索引） |
| `DBIndexedTableTest` | 22 | 表引擎（索引键，含 DBK 后续 lane） |
| `DBFixedKeySparseIndexedTableTest` | 1 | 表引擎（稀疏索引） |
| `NativeCodeRowCodecTest` | 1 | code 行编解码与 oracle 口径 |

- **口径**：与重建起点快照 `827c7dcc` 逐行名单一致（0 added / 0 removed）；基线 619/46/0/19 → 收口分支 626/46/0/19，新增 7 例全部通过。
- **名单落盘**：`evidence/rust-core/m5/db-full/failures-baseline-827c7dcc.txt`、`failures-r2-final.txt`、`comparison.txt`。
- **归属**：表引擎 / DBK 后续 lane；不属 `LS-2` 交付面，故不阻塞。

### 二、证据

- 全量 `:DB:test`（真 native `.so`）：基线 619/46/0/19（50 suites），收口分支 626/46/0/19（51 suites），失败名单逐行 diff 为空。
- 同批门禁：`cargo test` 971/0/0/0；mem 22 suites 151/0/0/0；DB 定向 78/0/0/0；header 308=308 PASS；proxygen `drift=0`；棘轮刷新后 `new=0 grown=0 stale=0 unexempted=927 baseline=572` PASS。

### 三、未决

- 46 条失败**未逐条归类到具体缺口**（仅按测试类归组）；DBK 后续 lane 需先做「失败形态 → 缺口」映射再开修。
- `NativeCodeRowCodecTest` 的 1 条可能压在 code 表口径上；若最终判为 LS-2 范围，需回滚本收口结论。

### 四、沙箱回滚与重建事实（必须留痕）

- **事实**：2026-12-18 收口过程中，任务沙箱被重置并重新 clone 仓库；回滚点＝`refs/heads/trae/agent-e7ccc44e5f97a0b8` 的 squash 快照 `827c7dcc`。此前本地产生的 `f07b9a52` 及其之前 12 个提交、8 个 worktree、`/tmp` 证据链、以及已安装工具链（GCC/JDK/Gradle/pwsh/native `.so`）全部丢失。
- **残留搜索**：`/trae/shared`、`/workspace`、`/tmp`、`git stash`、`refs`、worktree 目录均无 `f07b9a52` 或丢失提交的 patch/bundle；`.git` 仅 2 个 root commit、无 dangling 对象。故只能按对话记录重建。
- **重建分支**：`ls2/closeout-r2`（从 `827c7dcc` 建，不覆盖远端 `trae/…`，未 force）。重建提交：DA203/DA204 台账、`recordCount` 采纳 + 镜像夹 0 + 7 例、C11 建块行写切内核、E0 drain 空 poll 修复 + 生产形状 5/5 回归 + drain 上限、门禁与证据。
- **历史形状损失**：快照 `827c7dcc` 本身是 squash root，且**已包含** W2 的 `FieldkeyTxn::abort` 修复与 0x35 键序代码（`engine.rs:1168-1193`、`tests/binary_indexed_key_ffi.rs`）。因此“把 W2 拆成 abort 独立提交 + 键序提交”在不制造回退-重放假提交、或不重写已发布 ref 的前提下**无法重建**；按“不硬凑”原则不做人工回退提交。语义与用例在快照中保留，此处登记为**历史形状损失**。
- **影响**：重建版本与原版本不保证逐字节一致；语义、断言与门禁口径保持一致（重建后四元组见 §二）。

---

## 复核更正（2026-12-18，master `726bea6a`）

本节只更正 `DA204` / `DA205` 的**证据状态**，不改写原裁决原文；原条目数字与结论保留原样。**本更正只影响证据状态，不改 `LS-2` 的范围裁决**。

### 一、DA204 证据复核

- **成立**：三处缺陷的代码位置与原文一致（`code/StringDiffUtils.java:174-179` 的 `start = line.start;`、`code/CommentHistoryAdapterV0.java:95-97` 的主键区间删除、`:86` 的 `AddressKeyRecordIterator` 遍历行号主键表）。
- **不成立（用例载体）**：`CommentHistoryAdapterTest` 在 master 不存在；`StringDiffTest` 存在（15 个 `@Test`，方法名全部为 `testGetDiffLines_*` / `testGetLineDiffs_*` / `testReplace` / `testTheBiggness_NoOptimization`），但没有 `testRoundTrip_MultiLineReorder`、`testRoundTrip_CrlfToLf` 这两个方法，也没有 `@Ignore`。原文「`StringDiffTest`（2 个 `@Ignore`）、`CommentHistoryAdapterTest`（2 个 `@Ignore` + 7 个 `Assume`）」在 master 无法对应。
- **不成立（读数）**：`ghidra/program/database/code` 测试目录 `@Ignore` 计数为 **0**（`Ghidra/Framework/DB/src/test/java/db/code` 目录不存在），故 `70/0/0/18` 的 18 skip 缺少载体；该读数也未留 JUnit XML / 时间戳，**无法复现**。
- **结论**：缺陷登记本身维持原样，但三条**解除条件不成立**（对应测试不存在或未跳过），故 DA204 **不能作为已闭环依据**；解除前须先补回可复现的用例载体。

### 二、DA205 证据复核

- **成立**：`evidence/rust-core/m5/db-full/failures-r2-final.txt` 与 `failures-baseline-827c7dcc.txt` 逐行 diff 为空（各 46 行），名单级一致成立。
- **不成立（证据等级）**：两文件只有失败名单，没有原始 JUnit XML、运行时间戳与失败消息；也未逐条归因。故只能称「**名单级一致**」，不能据此称失败集合逐例同因、更不等于「0 新增失败」已被独立复核。
- **待裁决**：`NativeCodeRowCodecTest#rollbackUndoRedoStayReadableThroughBothPaths`（`Ghidra/Framework/DB/src/test/java/db/NativeCodeRowCodecTest.java:166`）属 code 表范围，而 DA205 §三 自己写的条件句是「若最终判为 `LS-2` 范围，需回滚本收口结论」；该条件**未解除**，因此「不阻塞 `LS-2`」对条目不成立，标记**待裁决**。
- **DA201 归因需重做**：DA201 把 `DBIndexedTableTest` 22/24 的根因记为「`key_shape` 不支持 Binary indexed key `0x35`（`-4`）」；而 master 的 `native/ghidra-native/src/db/btree/fieldkey.rs` 恰恰**支持** `0x35`——`key_shape()` 在 `:96-127` 对 `indexed == BINARY` 返回 `KeyShape::Var { pk_len: Some(primary_length) }`，单测 `:314` 断言 `key_shape(0x35) == Ok(KeyShape::Var { pk_len: Some(8) })`。结论与旧归因相反，需重跑带失败消息的用例重新定性，不能沿用 DA201 的旧归因。

### 三、影响面

- 受影响项：DA204 的解除条件、DA205 的证据等级与「不阻塞」适用性、DA201 的 `0x35` 根因表述。
- 不受影响项：`DA203` 与 `DA205` 除上述条目外的其余裁决、`LS-2` 五表范围收口结论、重建事实（§四）与门禁读数。

---

## DA206 LS-2 收口状态改为带条件：`NativeCodeRowCodecTest#rollbackUndoRedoStayReadableThroughBothPaths` 归 LS-2 范围（2026-12-18）

### 一、事实

- `NativeCodeRowCodecTest#rollbackUndoRedoStayReadableThroughBothPaths`（`Ghidra/Framework/DB/src/test/java/db/NativeCodeRowCodecTest.java:166`）在基线快照 `827c7dcc` 的失败名单（`docs/programdb/evidence/rust-core/m5/db-full/failures-baseline-827c7dcc.txt:46`）与收口分支 `abee42cd` 的失败名单（`docs/programdb/evidence/rust-core/m5/db-full/failures-r2-final.txt:46`）中均在列，两份名单逐行 diff 为空 ⇒ 该用例**不是新增失败**。
- 覆盖范围：用例建 `Instructions` / `Data` / `Comments` / `Prototypes` / `ContextTable` 五张 code 表并写入行，随后在 `endTransaction(false)` 后走 `undo()` / `redo()`，同时校验行本体与投影两侧（`NativeCodeRowCodecTest.java:166-260` 区段）。故其失败面同时落在 **code 表行路径 + 事务回滚/撤销重做**。

### 二、裁定

- 该失败**属 `LS-2` 范围**（code 表 + 事务回滚），**不适用** DA205 的「DBK / 表引擎残项」归类；DA205 中「46 条均不阻塞 `LS-2`」的结论**对该条回滚**（其余 45 条的归属与处置不变）。
- `LS-2` 收口状态改为**带条件**：存储层交付已合入且成立；**范围内 1 条失败未解除**，不宣称全绿。

### 三、影响

- 不改 `DA203` / `DA204` / `DA205` 其余裁决；DA205 的失败归属表、重建留痕与门禁读数保持原样，仅「46 条均不阻塞」对本条的适用性被回滚。
- 索引同步：`decision-log.md` 增 `DA206` 索引行；`STAGE-INDEX.md` 的 `LS-2` 状态补注「范围内 1 条 code 表失败未解除（DA206）」。

### 四、解除条件

- 该用例**转绿**；或明确**降级**并给出理由且**经用户确认**。
- 在上述任一条件达成前，该条目排入 `LS-2b` / 后续 lane 处理，不计入已交付。

> **条件回填（2026-12-20）**：条件已满足（DA220）——本条「带条件」的前提是 DB native 归零，
> `d0665be6` 口径下 `:DB:test` 为 `641/0/0/30`、失败集 `gone=46`/`new=0`；本条正文不改。

---

## DA207 LS-4 A13 写侧收口：W1/W2 合入 master，W3b 未下沉（2026-12-18）

### 一、事实

- PR #1 以 merge commit `0f300c92` 合入 master；父提交为 `52d63c3f`（master）与 `05500852`（`ls4/a13-integration` tip）；分支保留在 `05500852`。
- A13 提交链：`1846336b`（W1 `ADDRESS MAP` V1 行写）、`f85aa290`（W2 FileBytes 创建测试/接线）、`26e2b546`（fmt 排序）、`66672632`（W2 测试/实现修复）、`05500852`（Scope-B 基线刷新）；W1/W2 的合并提交为 `94a3cb6e`/`3b87383e`。
- ABI：`GN_ABI_VERSION` 仍为 `0x0001_0006`；新增导出按 append-only 追加：`gn_addr_map_put_entries`、`gn_addr_map_append_entry`、`gn_fb_append_row`，不改既有 struct/导出/错误码。
- 开关：`ghidra.db.nativeA13Write.enabled`，默认 `false`；开关关时走 Java 行写，开关开但 DLL/build-id/ABI/符号不可用时抛 `UnsupportedOperationException`，不静默回退。
- CI（PR 与 master 各一轮）：
  - PR run `50234436947`（thin-shell-gate #13）：success；`proxygen --check` drift=0、ScopeA 0、生成物零容忍 PASS、Ratchet `new=0 grown=0 stale=0 unexempted=928 baseline=573`、R8 PASS；`cargo test --offline --lib` 662 passed / 0 failed。
  - master run `50235686940`（thin-shell-gate #14）：success；Ratchet 同上；`mem-regression` 151/0/0/0。
  - `Build Ghidra` #48/#49 仍失败在既有 `:DB:ip`（`SymbolRowDump.java` / `IndexStreamTiming.java` 缺 IP 头），与 A13 无关。
- W3a：`FileBytesAdapterV0.deleteFileBytes`（merge 树 `:163-171`）只做 `table.deleteRecord` / `invalidate`，不调用 `DBBuffer.delete()` / `BufferMgr.releaseBuffer()`；删除后 original/layered 两条链缓冲不回收，W3b 因此未启动，删除路径仍走 Java。

### 二、裁定

- A13 的 **W1/W2 已合入 master `0f300c92`**；写侧行创建/键分配/列编码校验已下沉。
- A13 **W3b 未下沉**（删除不释放），删除路径继续 Java；**A13 仍属部分收口/阻塞，不宣称完成**。
- 开关默认 `false`，产品写路径在默认配置下仍走 Java；A13 写侧下沉尚未成为默认产品路径。
- 本条为追加收口记录，不改 `DA179` / `DA203` 原文；ABI 维持 `0x0001_0006`，不 bump。

### 三、证据

- 收口证据：`docs/programdb/evidence/ls4-a13/20261218-closeout/report.md`（commit / run id / 读数）。
- 门禁基线：`docs/programdb/tools/thin-shell-baseline.json` `entryCount=573`；`FileBytesAdapterV0.java|createFileBytes|R1` 由 `05500852` 入账。
- W3a：`FileBytesAdapterV0.java:163-171`（merge 树）只删行；`DBBuffer.delete()` 是释放 API 但该路径未调用。

### 四、残余与解除条件

- **W3b（删除下沉）**：以 W3a 结论为闸门；当前判“不释放”。解除条件（任一）：① 用户明确接受“删除不释放”并签字，W3b 只下沉删行；② 另立 DA 修缓冲释放并取证后再下沉。未达成前删除路径停 Java，不计入已交付。
- **开关默认 false**：A13 写侧下沉在默认配置下未启用。解除条件：两语料写后读回/对拍证据齐 + 用户批准 → 灰度翻默认 `true`；出问题可 `-Dghidra.db.nativeA13Write.enabled=false` 退回 Java（行字节一致，无数据迁移）。
- **A13 片级关闭**：需 W3b 决策 + 开关灰度结论 + CI 无新增失败 + 用户签收；在此之前 `STAGE-INDEX` 标“部分收口/阻塞”。
- `Build Ghidra` 的 `:DB:ip` 属既有失败，不因本条解除；作为环境残项另行跟踪。

---

## DA208 T2 ABI #1/#3：A13 三导出加 `out_root`，错误码 `-12..-15`（2026-12-18）

### 一、事实

- A13 三个导出在末尾追加 `int64_t *out_root`：`ghidra_native_db.h:2836`（`gn_addr_map_put_entries`）、`:2847`（`gn_addr_map_append_entry`）、`:2876`（`gn_fb_append_row`）；成功写最终根，失败但已写并回滚写回滚后最终根，坏句柄写 `-1`，`out_root == NULL` 报 `-4`。
- 删除四个根持久化函数：`put_body_persisting_root`、`delete_key_persisting_root`、`persist_master_root`、`patch_root`（f70 坐标 `engine.rs:1037/2676/3369/3457`；集成树已无命中）；flat 桩 `table.rs:578/749` 同步删除。
- A13 写路径改调 `put_body`/`delete_key`/`put_body_with_allocated_key`，把 root 交给 `out_root`；Java `NativeA13Write` 在 `check` 前 `adoptRoot`（`:397-399`），经 `Table.updateRootBufferIdFromNative`（`Table.java:317-321`）写回 `TableRecord.setRootBufferId`。
- 错误码新增 `-12 GN_E_DUPLICATE_KEY`、`-13 GN_E_NOT_EMPTY`、`-14 GN_E_ROW_INVALID`、`-15 GN_E_INVALID_KEY`（`ghidra_native_db.h:122-135`）；Java 映射见 `NativeA13Write.java:76-79/411-416`、`NativeTableStorage.java:133-136/1820-1836`。
- CI（集成 SHA `6c9887ba` 的新 run）：base-tests `18/0/0/0`、3 类（run `50259124431`）；thin-shell-gate `cargo test 662 passed / 0 failed`、Ratchet `new=0 grown=0 stale=0 unexempted=928 baseline=573`、ScopeA/Generated/R8 全过（run `50259124362`）；mem-regression `151/0/0/0`、22 类（同 run）。

### 二、裁定

- **A13 root 所有权回到 Java**：内核不再理解/改写 master root 列；A13 只负责行与键，root 由 `TableRecord` 既有路径持久化。
- **错误码具体化**：A13 的状态/行/键拒绝不再压进 `-4/-7`；`-4` 仍只表示纯描述符/参数错误。
- C11 `gn_mem_struct_add_block` 的 12 参签名本批不动（见残余）。

### 三、证据

- 头文件：`ghidra_native_db.h:122-135`（错误码）、`:2836/2847/2876`（三签名）。
- Java：`NativeA13Write.java:213-217/250-253/326-335/397-399`；`NativeTableStorage.java:133-136/1820-1836`；`Table.java:317-321`。
- Rust：`addr_map_write.rs`（`RowWriter::put/delete` 改调普通 put/delete）、`file_bytes_row.rs`、`btree/engine.rs`（删除四个函数）、`btree/table.rs`（删 flat 桩）。
- 测试：`tests/ls4_a13_addr.rs`、`addr_map_write.rs`/`file_bytes_row.rs` 内联测试、`AddressMapA13WriteTest`、`FileBytesA13CreateTest`。

### 四、残余

- **C11 12 参改造暂缓**：审计 #5 的 request/result struct 不在本批；C11 仍 append-only。
- **Java 侧未本地编译**：本沙箱无 JDK/Gradle，Java 改动以 CI base-tests 18/0/0/0 为证据。
- A13 W3b 仍未启动、开关默认 `false`（DA207 不变）；A13 仍属部分收口/阻塞。
- T2 冻结点版本 bump 见 DA209。

## DA209 T2 ABI #2/#4：`gn_mem_sources` 48B struct，版本检查 `minor>=6`（2026-12-18）

### 一、事实

- `gn_mem_bind_sources` 改为单 struct 指针：`ghidra_native_db.h:2523-2533` 定义 `gn_mem_sources`（`size` 偏移 0、总 48 字节、8 字节对齐），`:2535-2536` 为 `(gn_handle, const gn_mem_sources*)`。
- 字段顺序/偏移：`size` 0、`subs_root` 4、`file_bytes_root` 8、`addr_blob_len` 12、`addr_blob` 16、`space_ids_len` 24、`special_ids_len` 28、`space_ids` 32、`special_ids` 40。
- 旧 8 参导出**删除**，不保留双版本；Rust `ffi_mem.rs` 与 Java `NativeMemBindings.java:40-51/135-145` 同步改为 struct；`NativeImageSources`/`MemoryMapDBAdapterV3Base` 调用点不变。
- 版本：`GN_ABI_VERSION` 仍 `0x0001_0006`（`lib.rs:64`）；`NativeMemoryView` 与 `NativeA13Write` 改为 `major==1 && minor>=6`（`NativeMemoryView.java:106-110/817`、`NativeA13Write.java:69/513`）；build-id 仍是混合构建硬守卫。
- CI：同 DA208 的 run（base-tests `50259124431`、thin-shell `50259124362`；`GN_ABI_VERSION=0x0001_0006`）。

### 二、裁定

- **采用 size-versioned struct**：以后加 source 字段只追加尾部并抬 `size`，不再开 `_v2` 导出或继续加参数。
- **删除旧签名**：T2 前 ABI 可变，仓库内调用点已全部迁移；不保留 wrapper。
- **T2 前不按每次改动 bump**：build-id 为兼容主守卫；T2 冻结点升 `0x0001_0007` 并改精确匹配。

### 三、证据

- 头文件：`ghidra_native_db.h:2523-2536`。
- Java：`NativeMemBindings.java:40-51/135-145`；版本检查 `NativeMemoryView.java:106-110/817`、`NativeA13Write.java:69/513`。
- Rust：`ffi_mem.rs`（struct 解包、`size>=48` 校验）；`tests/c11_add_block_no_jvm.rs`、`tests/mem_c2h_derived_no_jvm.rs` 已改 struct。
- CI：base-tests `50259124431`、thin-shell `50259124362`。

### 四、残余

- **T2 冻结点**：`GN_ABI_VERSION` 升 `0x0001_0007`，`EXPECTED_MINOR=7`，`minor >=` 改精确 `minor ==`；冻结点后破坏性/追加 bump minor，行为修复只更新 build-id。
- **Java 侧未本地编译**：以 CI 为证据。
- C11 12 参改造仍暂缓（同 DA208）。
- `gn_mem_sources` 未来字段只能追加；旧内核按 `size` 忽略尾部。

## DA210 遗留登记：模板治理/脏分支/W3b/A12/CI 现状（2026-12-18）

### 一、事实

- **模板治理**：`proxygen` 生成的 3 个 proxy 壳（`MemoryBlockDB`、`MemoryMapDBAdapterV3`、`MemoryMapDB`）头部无许可头。本次以 `Ghidra/Framework/SoftwareModeling/certification.manifest` 的回退通道解决 `:SoftwareModeling:ip`（任务口径 9 行；当前 manifest 相关入口见 `:32-39`），**不在本批改生成物**。
- **生成物自带许可头的代价**：需另开单改模板并重生成；注意产品副本的 `plan`/`typemap` 与入库输入不一致，直接按产品副本重生成会产生额外漂移。
- **脏分支**：远端 `fix/db-ip-headers` 的 `e177df38` 误把 `t2-dbip/t2-dbip.patch` 与 bundle 提交进仓库；master `ea445c2b` 未包含（`git ls-tree -r ea445c2b | grep t2-dbip` 无命中）。清理该分支需要 force，未执行，等明确授权。
- **W3b**：A13 删除下沉未启动。W3a 已判 `FileBytesAdapterV0.deleteFileBytes` 只 `invalidate`，不调用 `DBBuffer.delete()`/`BufferMgr.releaseBuffer()`，original/layered 两条链的 `DataBuffer` 不回收（`FileBytesAdapterV0.java:148-157`）。
- **A12**：`shell32` 逐字节对拍未就绪，缺按 L2 pair 重生成的基线库与语料；未开始。
- **CI 现状**：master `ea445c2b` 的 `Build Ghidra` 首次全绿（run `50269313732`，`BUILD SUCCESSFUL in 7m 27s`）；`thin-shell-gate` `cargo test 662 passed / 0 failed`、Ratchet `new=0 grown=0 stale=0 unexempted=928 baseline=573`；`mem-regression` `151/0/0/0`。

### 二、裁定

- **模板**：本批接受 manifest 回退，不改生成物；生成物自带许可头另开单，先解决 plan/typemap 输入一致性再重生成。
- **脏分支**：不清洗、不 force；master 不受影响，等待用户明确授权后再处理。
- **W3b**：暂不启动；“删除不释放”是否可接受、是否在该前提下下沉，待拍板。
- **A12**：暂不排期，等基线库与语料就绪。
- **CI**：以上读数作为 master 健康基线，后续 ABI/文档改动以此为对照。

### 三、证据

- 模板/许可：`Ghidra/Framework/SoftwareModeling/certification.manifest:32-39`；生成物无许可头为本次 `:SoftwareModeling:ip` 的直接原因。
- 脏分支：`git ls-remote origin refs/heads/fix/db-ip-headers` → `e177df38a7eb391b3fe9764c6b1e9d731e659eb4`；master 无 `t2-dbip/`。
- W3a：`Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/mem/FileBytesAdapterV0.java:148-157`。
- CI：`Build Ghidra` run `50269313732`；`thin-shell-gate` 与 `mem-regression` 读数为同一 master `ea445c2b`。

### 四、残余

- 模板改造单未开；生成物仍无许可头，依赖 manifest 回退。
- `fix/db-ip-headers` 仍含误提交的 patch/bundle；未 force 清理。
- W3b 未启动；删除路径仍走 Java，buffer 不释放。
- A12 未开始；缺基线库/语料。
- 本条目只登记现状，不改变 DA207/DA208/DA209 的既有裁定。

## DA211 W3b 裁定：选 A，删除留 Java、A13 记「部分收口」（2026-12-18）

### 一、事实

- **裁定选 A**：保持 Java `FileBytesAdapterV0.deleteFileBytes` 与现状，A13 记为「部分收口」，W3b 不启动；删除路径继续走 Java。
- **B 被否**：接受「删除不释放」并把删行下沉内核，会把该语义固化成内核契约，且并不修复 original/layered 链的 DataBuffer 泄漏；后续修释放要再改一次已下沉的删除契约。
- **C 单独立项**：先做 buffer 释放取证（所有权、引用计数、其他持有者、保存/重开、undo/redo），再谈释放与下沉；不属于 A13/W3b。
- **坐标纠正**：本基线 `a06f6ade` 的真正删除点是 `FileBytesAdapterV0.java:163-168`；先前引用的 `:148-157` 实际是 `refresh()` 收尾与 `refreshFileBytesAfterNativeWrite()`，不是删除方法。
- **证据留存**：决策对比原文已原样复制为 `docs/programdb/evidence/ls4-a13/20261218-closeout/w3b-decision.md`（sha256 `fea374d695c0d892948ebd38e735cdb100d15e9eda9425368f2182da7d17a9d2`）。
- **已验证（静态）**：`deleteFileBytes` 只 `table.deleteRecord` + `invalidate`（`FileBytesAdapterV0.java:163-168`）；`invalidate` 只置 `invalid=true`（`FileBytes.java:271-273`）；`DBBuffer.delete()` 才释放底层（`DBBuffer.java:268-272`），删除路径未调用。
- **未验证**：保存/关闭/重开后未释放的 DataBuffer 是否持久保留；除 `FileBytes` 两个 `DBBuffer[]` 外是否还有其他持有者；长跑 create/delete 的增长曲线。

### 二、裁定

- **A 为当前唯一执行项**：不新增 `gn_fb_delete_row`，不改 ABI，不动 `deleteFileBytes`；A13 状态保持「部分收口/阻塞」，不宣称完成。
- **B 不启动**：除非用户明确接受「删除不释放缓冲」并签字，否则不把删除语义下沉；本次未签字，故否决。
- **C 另立 DA**：先立项做 buffer 生命周期取证，取得持有者证据后再决定是否修释放、是否下沉；不并入 A13。

### 三、依据

- **W0 规格默认不下沉**：W3a 判「不释放」时，默认不启动 W3b；只有用户明确接受才放行（`ls4/a13-spec.md:125-127`、`:435-445`）。
- **B 的代价**：只搬删行、不修泄漏；把「删除不释放」写进内核后，未来修释放需要兼容旧行为或再加一层，复杂度更高。
- **C 的影响面**：跨 `FileBytes`/`DBBuffer`/`BufferMgr`/undo/保存重开多个域，属存储层语义改造，明显超出 A13 行写范围。

### 四、证据

- 决策对比：`docs/programdb/evidence/ls4-a13/20261218-closeout/w3b-decision.md`（§2 对比表、§6 推荐）。
- 代码坐标：`FileBytesAdapterV0.java:163-168`（删除）、`:181-186`（layered 创建）、`FileBytes.java:62-73`（两个 `DBBuffer[]`）、`:271-273`（invalidate）、`DBBuffer.java:268-272`（delete）、`BufferMgr.java:898/1134`（release/delete）。
- 既有债务：`docs/programdb/design/l2-slice-index-filebytes.md:181-186`。
- 前置台账：DA207（A13 部分收口）、DA210（W3b 登记为未启动）。

### 五、残余

- W3b 不启动；删除仍 Java，original/layered DataBuffer 仍不释放。
- C 未立项；持有者/引用计数/保存重开证据均未取证。
- 保存后是否持久保留未实测；不得据此宣称「关闭即回收」。
- 本条目只落 W3b 裁定，不改变 DA207/DA208/DA209/DA210 的既有事实。

---

## DA212 C11 `gn_mem_struct_add_block` 改 request/result 结构体：旧 12 参删除、容量不足 `-9` 零副作用（2026-12-18）

### 一、决策

- **签名**：`gn_mem_struct_add_block` 由 12 个位置参数改为 `(gn_handle bm, const gn_mem_add_block_req *req, gn_mem_add_block_res *res)`（`native/ghidra-native/include/ghidra_native_db.h:2867-2869`）。
- **形状**：req `gn_mem_add_block_req` **88 字节 / align 8**，res `gn_mem_add_block_res` **16 字节 / align 8**，各以 `uint32_t size` 作首字段（offset 0，`ghidra_native_db.h:2800-2821`）。
- **三方同值断言**：Rust `const`/`offset_of!`（`src/db/mem_struct.rs:379-395`）、C `_Static_assert`/`static_assert`（`ghidra_native_db.h:2824-2865`）、Java `NativeMemoryView` 静态初始化（`:309-311` → `checkAddBlockRequestLayout()`/`checkAddBlockResultLayout()`，`:314`/`:334`，不匹配抛 `ExceptionInInitializerError`）。
- **旧 12 参导出直接删除**：不留兼容薄壳、不留双版本；Rust 侧 `#[allow(clippy::too_many_arguments)]` 同时删除。业务逻辑仍在 `add_block_impl`，新 3 参导出只做解包/校验/结果回填。
- **容量语义**：`sub_count > sub_keys_capacity` 返回 `GN_E_BUFFER_TOO_SMALL (-9)`，且**在任何编码、`scan_table`、写行、投影、事件之前**拒绝，**零副作用**；`res.block_id=-1`、`res.sub_count` 回填所需数量。
- **size 语义**：`req.size < 88` / `res.size < 16` → `-4`（`res.size < 16` 时结果字段完全不写）；`req.size > 88` / `res.size > 16` 只读/只写已知前缀，尾部忽略/不动；`req.reserved != 0` → `-4`。
- **形态不变**：Java `addBlockNative` 的 `AddBlock` 返回形态与全部调用点不变（`Ghidra/Framework/DB/src/main/java/db/NativeMemoryView.java:3084`/`:3126`），只改组包/解包与 FFM 描述符。

### 二、版本策略

- `GN_ABI_VERSION` **保持 `0x0001_0006`**（`native/ghidra-native/src/lib.rs:64`），本次不 bump。
- **T2 冻结点再升 `0x0001_0007`**（`EXPECTED_MINOR=7`，`minor >=` 改精确匹配），与 DA209 §二/§四结论一致；冻结点前 build-id 仍是兼容主守卫。
- 依据沿用 DA209：T2 前 ABI 可变，仓库内调用点已全部迁移，故删旧签名、不保留 wrapper；今后加字段只追加尾部并抬 `size`，不再开 `_v2` 导出或继续加参数。

### 三、门禁与证据

- PR #5（分支 `ls4/c11-struct`）以 **merge commit `694483cc`** 合入 master；父提交 `24efd3ac`（master）+ `9f46136e`（分支 tip）。
- 合并前门禁全绿：`thin-shell-gate`、`mem-regression`（**151/0/0/0**，22 类；workflow 内为硬断言 `.github/workflows/thin-shell-gate.yml:162-181`）、`Build Ghidra`。
- 证据：`docs/programdb/evidence/c11-struct/report.md`（布局三方同值 §2、语义与错误码 §3、测试矩阵 §4、本地执行读数 §5、规格冲突 §6、`mem-regression` 回归根因与修复 §8）。
- 测试矩阵（`native/ghidra-native/tests/c11_add_block_no_jvm.rs`）：容量恰好、容量差 1（`-9`+所需数量+零副作用）、`req.size=87`/`res.size=15`、空指针、坏句柄、表句柄不匹配、非法 sub kind 回滚、未来 size（req 96 / res 24）各一例；原 C11 的事件/投影/缺 base/占用或重复键用例保持。
- 未做（如实登记）：本沙箱缺链接器/JDK/pwsh，`cargo test`、Java 编译、`check-header-exports`、proxygen `--check` 与 Ratchet 均未本地跑，以 PR #5 CI 为唯一证据。

### 四、踩坑（工具契约类，换项目也会再踩）

- **现象**：PR #5 的 `mem-regression` 151 例中 17 例失败，全部 `java.lang.invoke.WrongMethodTypeException`；基线 `24efd3ac` 为 151/0/0/0。
- **根因**：**JDK 24+** 起，由 `MemoryLayout` 派生的 `VarHandle` 访问模式类型**多一个前导 `long` 偏移坐标**——`SET` 为 `(MemorySegment, long, carrier)void`，`GET` 为 `(MemorySegment, long)carrier`。`NativeMemoryView.addBlockNative` 的 **15 处** req/res 访问只传 `(segment, value)`，运行期方法类型不匹配。
- **正确写法**：`set(segment, 0L, value)` / `get(segment, 0L)`（结构体基址 0），已改于 `NativeMemoryView.java:3160-3181`；仓库内既有可参照写法：`Ghidra/Framework/Pty/src/main/java/ghidra/pty/unix/UnixErr.java:51`、`.../pty/windows/Win32Err.java:69` 均为 `get(cs, 0)`。
- **为什么难发现**：`WrongMethodTypeException` 不是 `IllegalStateException`，**不被** `addBlockNative` 的兜底 catch 捕获，直接冒泡到测试的建块步骤；只有真正建块的用例（17/151）踩到，其余 134 例不建块故仍绿。
- **最小探针**：复刻 88/16 布局 + 全部 15 个 `VarHandle`，旧调用形式复现 `cannot convert MethodHandle(VarHandle,MemorySegment,long,int)void to (VarHandle,MemorySegment,int)void`；加 `0L` 后全部通过（report §8）。
- **教训**：`MemoryLayout` + `VarHandle` 必须以 `accessModeType` 为准写访问，不能凭 `(segment, value)` 的直觉；size/offset 断言全绿**不等于**访问形态正确。

### 五、规格偏差（如实记录，不改设计）

- **坏句柄错误码**：规格写「`bm=0`/关闭句柄 → `-100`」；实际共享 `with_bm` 区分三态——`bm=0` 与 `gn_bmgr_dispose` 后的 tombstone 为 `-100`，而 `gn_bmgr_close` 后尚未 dispose 的句柄为 **`-3`**。本导出**不 remap `-3`**（remap 会改既有 ABI 语义、超出 C11 范围），测试用前两者覆盖 `-100`，`-3` 路径记在测试注释与本条。
- **三张表互换**：现有 `put_body` 语义下互换两张行表可能各写进正确的表而成功，故只覆盖**可在写前稳定观察**的 `addr_map_table` 错绑（空表缺 base → `-4`，零写入），与改造前一致。
- 两条偏差**只登记、不改设计、不改产品行为**；若要求 `gn_bmgr_close` 也报 `-100`、或要求行表互换可判，需另立规格/裁定。

### 六、影响与残余

- 对外接口：导出名不变、参数形态改变；新库中不存在旧 12 参签名（T2 前不保留兼容壳）。
- `GN_ABI_VERSION` 不变 ⇒ 装载层不以此拒配，破坏性由 build-id 守卫兜底；T2 冻结点按 DA209 升 `0x0001_0007`。
- C11 接口此后按 size-versioned struct 演进（追加尾部 + 抬 `size`），不开 `_v2`、不继续加参数。
- 本条只落 C11 结构体改造的决策与证据；不改 DA203（A02 登记）、DA208/DA209（T2 ABI）与 DA211（W3b）的既有结论，不动代码、不改证据报告。

## DA213 LS-5c 签名簇收口：M1/M2/M3 关账、A2/B1/C1/D1 接线裁定与五条出口实测（2026-12-19）

### 一、范围与结论

- **子片范围**：`LS-5c`（DA170 发号）= DataType 域签名簇三表——`Function Definitions`（Long key `0x03`）、`Function Parameters`（Long key `0x03`）、`Calling Conventions`（Byte key `0x00`）；设计 `docs/programdb/design/l2-slice-datatype-signature-design.md`，出口判据其 §5 五条。
- **`M1` 内核骨架（PR #6 合并 `b071a782`）**：三表行编解码下沉内核、独立开关 `ghidra.db.nativeDataTypeSignatureRowCodec.enabled` 默认关；长键两表复用 a/b 形态；`Calling Conventions` 补「定宽键 + 变长记录」分支（`FkMode::FixedVar` → `insert_fixed_var_key`，复用既有 `gn_table_put_fieldkey`，不新增导出）；`ByteField` 的 `KeyOrder 0x00` 改有符号（§7.1.3）。边界：type-6 满叶分裂未实现、变长记录超约 1014 字节内联上限被拒。
- **`M1c` 构造负载夹具（PR #7 合并 `405eeb23`）**：`SignatureClusterRecordDiffTest` 在 M2 接线之前以夹具级绑定做两腿编码；修复 `nonKeyFieldTypes()` 多切一列导致 `Calling Conventions` 拿到空字段类型 → 内核选 `Fixed{0}` → `-101`（失败跑 `50358191732`，改为直接返回 `Schema.getEncodedFieldTypes()`）；证据 `evidence/ls5c-signature/20261219-m1c`。
- **`M2` 产品接线（PR #8 合并 `ae92e19d`）**：`CallingConventionDBAdapterV0` 经 `Table.putRecordNativeFieldKey` 写 CC 行，开关关/原生不可用时回退 Java `putRecord`（裁定见 §二）。
- **`M3` 出口取证（PR #9 合并 `bf5db8a8`，分支 tip `4f68d891`；父 `ae92e19d` + `4f68d891`）**：`SignatureClusterProductWiringDiffTest` 走产品接线双腿，落盘 `.gbf` 供 Java 与 `dbdump` 共读；五条出口实测全绿（§三）；证据 `docs/programdb/evidence/ls5c-signature/20261219-m3/`。
- **结论**：`LS-5c` 关账。签名开关**仍默认关**，翻默认另立单；`LS-5a`（DT 开关）与 `LS-5b`（叶开关）的翻默认同样仍是独立单，本条不代为完成。

### 二、M2 接线四项裁定（A2/B1/C1/D1）及理由

1. **A2：签名开关不改变长键两表的存储路径。** `Function Definitions` / `Function Parameters` 已由全局 `ghidra.db.nativeTable.*` 开关覆盖，签名开关只做分类；不选 A1（开关关时强制回 Java，与「关闭时行为与现状完全一致」冲突），不选 A3（新增内核 body 编解码会扩 ABI 面）。**措辞校正**：这两表由内核拥有的是**内核行写**（native table put），body 仍由 Java `DBRecordCodec` 编码，不写成「native 编码」。
2. **B1：`Calling Conventions` 走 `db.Table` 内部写缝。** 新增 `Table.putRecordNativeFieldKey(DBRecord)`（`Ghidra/Framework/DB/src/main/java/db/Table.java:1507`）：内部完成 `DBRecordCodec` 编 body、`NativeFieldKeyTable.put`、root 与 recordCount 回写，全部在 `DBHandle` 锁内；adapter 只做开关判断与 Java 回退（`CallingConventionDBAdapterV0.java:167-173`）；不做整表 `TableStorage` 下沉（B3）。
3. **C1：只补 recordCount。** 与 Java `putFieldKeyRecord` 等价（插入 +1、替换不变）；`maxKey` **不记**，登记为既有语义差异（Java field-key 路径本身不跟踪 maxKey）。
4. **D1：活性自证用计数。** CC 计 `NativeFieldKeyTable.puts()`（经 `Table.nativeFieldKeyWriterPutsForTest()`），长键两表计 `NativeTableStorage.rowWrites()`；表述为「内核行写生效」，不声称内核 body 编码。

### 三、M3 证据与五条出口结论

1. **行等价**：构造负载（3 CC + 3 FD + 3 FP，含 `Call Conv ID` 回指与 `Parent ID` 父子）在 Java 腿与内核腿 digest `6fbd7611…a434`，`digest.match=true`；rowCounts `[3,3,3]`；CC id `[2,3,4]`（adapter 自 `FIRST_CALLING_CONVENTION_ID` 顺序分配）；D1 `kernelFieldKeyPuts` Java 0 / 内核 3。
2. **零行兜底**：三表两语料 `-noanalysis` 均 0 行，故只验空表形状（`version`/`keyType`/`fieldTypes`/`iteratorRows`/`mirrorCount`；`root` 是分配器状态，只记录不比较），**不声称行等价**；行等价由第 1 条构造负载背。
3. **跨引擎互读**：内核写 → 关全部 native 开关重开同一 `.gbf`，Java B+ 树读回逐字节同；Java 写 → `dbdump --verify` 同值。
4. **无 JVM 读**：`dbdump --verify` 两腿各 `RESULT: PASS`，三表各 `count=3`，与 Java oracle（`TableRawRowDigest.java` 形状：长键 8 字节大端、短键原字节、body 按列长度前缀）一致。复用既有 `dbdump` 能力，未新增导出、未扩 ABI。
5. **非退化（native 口径，口径同基线）**：`:DB:test` **630/46/30**（失败集 `new=0 gone=0`：`DBFixedKeyIndexedTableTest` 22 + `DBIndexedTableTest` 22 + `DBFixedKeySparseIndexedTableTest#testFixedKeySparseIndex` 1 + `NativeCodeRowCodecTest#rollbackUndoRedoStayReadableThroughBothPaths` 1）；`:SoftwareModeling:test` **1188/1/3**（唯一失败 `UnionDBTest#testDeleteMany`，`new=0`；仍为 native-only 待复核项，不计新增噪声）。

### 四、偏差与限制（如实登记）

- **落盘形态偏差**：M3 用 `DBHandle.saveAs` 产出真实 `.gbf`（由 Java 与 `dbdump` 共读）代替设计 §7.1.4 原定的 analyzeHeadless 临时工程壳；**已裁定接受**。差别是无工程副本与 headless 调用，但保留「同一份落盘库被两引擎共读」的实质。
- **夹具钉死**：`Function Definitions` 的 `Source Data Type ID` / `Source Sync Time` / `Last Change Time` 在夹具中钉常量；产品 `DataTypeManagerDB` 路径走 `UniversalIdGenerator.nextID()`（时间基）与 `System.currentTimeMillis()`，跨进程必然不同。钉值只为让跨腿逐字节比较有意义，**不改写路径**。
- **产品路径写不出 `0xff` 键**：`CallingConventionDBAdapterV0.removeFirstAvailableKey` 只分配到 `Byte.MAX_VALUE`；有符号键序由 M0（读，`ls5c_high:255`）与 M1c（写 + 读）覆盖，M3 不重复插 `0xff` 行。
- **M1 边界未覆盖**：type-6 满叶分裂未实现；变长记录超过约 1014 字节内联上限被拒；本片三行短名不触发。
- **`maxKey` 不记**：C1 只补 count；按 Java field-key 路径既有语义（不跟踪 maxKey）保留为登记差异。

### 五、基线重钉

- `:SoftwareModeling:test` native 口径 `takes` 1176 → **1188**：1176（run `50337185678` 基线）+ 7（`DataTypeSignatureNativeRowSwitchTest`，M1/PR #6）+ 1（`SignatureClusterRecordDiffTest`，M1c/PR #7）+ 3（`SignatureClusterNativeRowWiringTest`，M2/PR #8）+ 1（`SignatureClusterProductWiringDiffTest`，M3/PR #9）= 1188；failures 1、skipped 3 与失败集均不变。
- `:DB:test` `takes` **630 不变**：626（基线）+ 4（`NativeFieldKeyRowWiringTest`，M2/PR #8），已含在 630 内。
- 口径未变：`cargo build --release` + 模块 `ghidra_native.dll` + `native-mem.init.gradle` + `native-table-module.init.gradle`；换构建/init/run 口径须先重钉。
- 裸口径不重钉：M3 用例 native 门不过即跳过（SM skipped 3 → 4），裸口径失败集仍为环境缺失，不作基线。

### 六、提交、影响与残余

- 合并链：PR #6 `b071a782`（M1 内核）→ PR #7 `405eeb23`（M1c 夹具）→ PR #8 `ae92e19d`（M2 接线）→ PR #9 `bf5db8a8`（M3 取证，head `4f68d891`）。
- 对外接口：未新增导出、未改 `GN_ABI_VERSION`、未改 `.gbf` 布局、未改开关默认值（签名开关仍 `false`）。
- 翻默认（签名开关）另立单，与 `LS-5a` 的 DT 开关、`LS-5b` 的叶开关同；本条不把 a/b 标完成。
- 证据目录 `docs/programdb/evidence/ls5c-signature/20261219-m3/`（`report.md` / `store-manifest.json` / `source-hashes.json`；`.gbf` 只落 `build/`，不入库）。
- 本条只落收口台账与裁定/读数引用；不改产品代码、不改 ABI/版本号、不改证据报告数字。

## DA214 LS-5 余项 R3 解除：二级索引内核句柄跨 undo/redo 失效（native-only）修复与红→绿证明（2026-12-19）

**裁定**：R3 解除。`UnionDBTest#testDeleteMany` 在 native 口径下「undo→redo 后组件清单读空」的根因是**二级索引缓存的 native 句柄在 undo/redo 后仍指向已被释放的表 root**，与页层无关。修复为 `Table` 三条 native-storage reset 路径统一释放索引句柄（4 文件 +142，含 1 个回归用例），PR #10 merge `842752c0`。R4/R5 与各开关翻默认仍未做；本条不改任何开关默认值、不改 ABI、不改 `.gbf` 布局。

### 一、症状与最小复刻

- 现象：native 口径（只开 `ghidra.db.nativeBufferMgr.enabled`）下，`UnionDBTest#testDeleteMany` 在 `endTransaction(true)` → `undo()` → `redo()` → 新事务之后，`getDefinedComponents()` 为空、`toString()` 输出 `Union TestUnion { }`，而 `getLength()==2` 正确；纯 Java 腿全绿。
- 最小复刻（`UnionDBDeleteProbeTest-strict`，run `50391254791`）：undo 与 redo 之间**不做任何读** → `AFTER_REDO_COMPONENTS=0`；中间读一次 `getDefinedComponents()` → 3；纯 Java 两式皆 3。中间读会先把游离 union 记录标 deleted、之后走内存组件列表返回旧值，属**假通过**，故回归用例按 strict 形态写（`UnionDBIndexHandleUndoRedoTest:85-99`）。

### 二、根因（两层，缺一不成立）

1. 内核层：`reset_tables_on_bmgr`（`native/ghidra-native/src/db/btree/engine.rs:418`）在 undo 释放 root buffer 时把 `engine.root` 置 `-1`（函数注释原文：the table reads empty until the shell re-binds it）；`gn_bmgr_redo`（`native/ghidra-native/src/db/ffi_bmgr.rs:861`）之后也只做同样的重校验，**不恢复 root**。
2. Java 层：`Table` 的三条 native-storage reset 路径（`Table.java:239` reset / `:260` close / `:423` 失效处置）只把主表 `nativeStorage` 置空重选；二级索引不是 `Table`，`DBHandle.reloadTables()` 的重绑遍历到不了它们。`FieldIndexTable.releaseNativeHandles()`（`FieldIndexTable.java:375`）此前既无 `@Override` 也无任何调用点，其缓存的 writer / point-query 内核句柄继续挂在 root `-1` 上 → `ParentId` 点查询静默返回 0 行。
- 为什么 `Length` 是对的：`Length` 来自 union 主记录（主表），只有组件列表走 `ParentId` 二级索引。

### 三、诊断链（七轮 CI，逐层排除）

| run | 目的 | 结论 |
|---|---|---|
| `50378927687` | R3 复现（同 run 内 Java-only / native 对照） | Java 31/0/0/0 全绿、native 31/1 仅 `testDeleteMany` 红；失败是断言 `Composite mismatch`，组件 dump 为空 |
| `50380153488` | 开关二分（四份显式 init 脚本） | 只开 `nativeBufferMgr` 即复现；只开 `nativeTable` 时该开关在结构上不生效（`NativeTableStorage.java:516-519` 要求三开关同开），退化为纯 Java 并全绿；managed 非必要 |
| `50383742263` | Rust 探针 v1（缓存淘汰） | created 变体卡在探针自身的淘汰前置（`target page 6 was not evicted`），H1 未判 |
| `50384496947` | Rust 探针 v2（强制淘汰） | 4 条全过：强制卸载后 `probe_cache_slot` 的 id/empty/字节与两条读路径（复制、零拷贝 view）均返回提交字节 → **页层证伪** |
| `50385506726` / `50386874170` / `50388663989` | Java 探针 v1/v3/访问器 | 两腿（只 bmgr / 纯 Java）逐行相同；`getDefinedComponents`/`getComponents`/`toString`/`getComponent(i)` 全部 3 组件 → 访问器层证伪 |
| `50390037647` | 单方法 vs 整类 | 单方法运行即红（1/1）→ 同 JVM 顺序/共享状态假设排除 |
| `50391254791` | strict vs 中间读 | 「undo/redo 之间不读就丢」确认，复现姿势最小化到两条方法 |

### 四、修复（4 文件 +142）

- `db/IndexTable.java`：新增包内 `releaseNativeHandles()` 默认 no-op，注释写明「句柄不能比它打开的 root 活得久；仅按 root id 作键不够，因为 undo/redo 可能恢复同一 root id 而异物」。
- `db/FieldIndexTable.java`：给既有 `releaseNativeHandles()` 补 `@Override`（关闭 native writer / point-query 句柄）。
- `db/Table.java`：新增私有 `releaseNativeIndexHandles()`，遍历 `secondaryIndexes` 调各索引的释放，并在三条 reset/close/invalidate 路径调用。
- 新增 `UnionDBIndexHandleUndoRedoTest`（strict：删除组件 → 整事务提交 → undo → **不读** → redo → 新事务 → 断言 Length 2 / 组件 3）。

### 五、红→绿与基线重钉

- 红：只放新测试、不打产品修复（native DLL、只开 `nativeBufferMgr`），run `50394966730` → `{'tests': 1, 'failures': 1, 'errors': 0, 'skipped': 0}`，`java.lang.AssertionError: expected:<3> but was:<0>`，`UnionDBIndexHandleUndoRedoTest.java:97`。
- 绿（PR #10 三 check）：`thin-shell-gate` success（run `50395023659`）；`mem-regression` success 且 `151/0/0/0`（`classes: 22`）；`Build Ghidra`（`build (ubuntu-latest)`）success；`base-tests` 亦 success。
- native 全量（run `50395109847`，标准 recipe：`cargo build --release` + 模块 DLL + `native-mem.init.gradle` + `native-table-module.init.gradle`）：`:DB:test` **630/46/30**（`classes=52`，46 条与 `failures-r2-final.txt` 逐条一致，`new=0 gone=0`）；`:SoftwareModeling:test` **1189/0/3**（`classes=133`，`new=0`，`gone=1`＝`UnionDBTest#testDeleteMany` 转绿）；`SignatureClusterProductWiringDiffTest` 1/0/0/0、`UnionDBIndexHandleUndoRedoTest` 1/0/0/0。
- 与 DA213 预钉的 `1189/1/3` 差 1 条即上述 `gone`：2026-12-19 用户裁决「认可 gone=1（SM 1189/0/3 正确，`testDeleteMany` 被修好）」。
- 基线重钉：`:SoftwareModeling:test` native 口径 **1188/1/3 → 1189/0/3**（+1 用例、1 条失败转绿）；`:DB:test` **630/46/30 不变**；口径与 DA213 相同，换口径须先重钉。

### 六、提交、影响与残余

- 合并：PR #10（head `43a0bf7a`）merge commit `842752c0`，父 `96b58d72` + `43a0bf7a`。
- 对外接口：未新增导出、未改 `GN_ABI_VERSION`、未改 `.gbf` 布局、未改开关默认值（`ghidra.db.nativeBufferMgr.enabled` 仍默认关）。
- 副作用面：`releaseNativeHandles()` 由「无调用者」变为三条 reset 路径调用，其余索引实现走基类 no-op；未改 `NativeIndexFieldIterator` 的取值流。
- 残余：**R4/R5 未启动**；`nativeBufferMgr`、LS-5a DT、LS-5b 叶、LS-5c 签名、A13、`nativeL2IndexRow` 的翻默认仍各自独立单，本条不动。

## DA215 LS-5 本轮不翻默认：开关与证据保留、翻默认另立单（2026-12-19）

**裁定（用户裁决）**：LS-5 本轮**不翻任何默认**。全局三开关 `ghidra.db.nativeTable.enabled` / `ghidra.db.nativeBufferMgr.enabled` / `ghidra.db.nativeManaged.enabled`，以及三个域开关 `ghidra.db.nativeDataTypeRowCodec.enabled`（a）/ `ghidra.db.nativeDataTypeLeafRowCodec.enabled`（b）/ `ghidra.db.nativeDataTypeSignatureRowCodec.enabled`（c），**全部保持 `false`**。本轮只保留开关代码与证据，翻默认另立单。

### 一、为什么不翻

1. **双闸下单独翻域开关零行为变化**：域开关只决定该域的记录行编解码是否走内核，真正的 native 路径还要全局三开关同开——`NativeTableStorage.isRequested()` 要求 `nativeTable` + `nativeBufferMgr` + `nativeManaged` 三个属性同时为 `true`（`NativeTableStorage.java:516-519`，注释原文 “The table switch alone is not enough”）。只翻 a/b/c 中任何一个，生产路径与翻前完全相同，翻默认既拿不到收益、也无法作为验收。
2. **真翻属产品默认行为变更**：全局三开关打开会改变所有用户的存储路径（页缓存、表根、事务 pin、undo/redo 可见性面）与性能特征，须独立评估升级/降级兼容、`.gbf` 布局与 ABI 冻结窗口、回退路径可用性。**这类变更需要另立单，并带版本窗口**，不能随 LS-5 收口顺带落地。
3. 双闸口径本身是有意设计（DA200 同步调用方线程、DA214 索引句柄修复都以「默认关」为前提取证），翻默认单必须重跑全门禁与基线重钉，与已钉的 630/46/30、1189/0/3 不可混用口径。

### 二、保留物（本轮交付即这些）

- **开关代码**：全局三开关与 a/b/c 三域开关的实现、门禁与回退计数全部保留，默认值不动；`releaseNativeHandles()` 由三条 reset 路径调用（DA214）。
- **证据**：DA213 的 LS-5c 出口证据（`docs/programdb/evidence/ls5c-signature/20261219-m3/`，两腿 digest `6fbd7611…a434`、rowCounts `[3,3,3]`、CC id `[2,3,4]`、D1 0/3、`dbdump --verify` 两腿 PASS）、DA214 的 R3 红→绿证据（红 run `50394966730`、PR #10 merge `842752c0`）。
- **native 基线（口径同 DA213/DA214）**：`:DB:test` **630/46/30**；`:SoftwareModeling:test` **1189/0/3**（失败 0，R3 解除后的重钉值）。
- **回归测试**：`DataTypeSignatureNativeRowSwitchTest`、`SignatureClusterRecordDiffTest`、`SignatureClusterNativeRowWiringTest`、`SignatureClusterProductWiringDiffTest`、`UnionDBIndexHandleUndoRedoTest` 全部保留在 master，默认关时按 native 门跳过或走 Java 腿。

### 三、重开条件（翻默认单的前置；DA221 改写为可勾选解冻清单，三项内容不变）

- [ ] **R4/R5 边界实测**：R3 已解除（DA214），但 R4/R5 未启动；翻默认前须补齐两者的边界实测与失败形态登记。
- [ ] **五维矩阵**：全局三开关 × 域开关（a/b/c）的 on/off 组合必须逐格实测并留读数，不允许「只翻一档」当验收（DA214 的开关二分已证明单开 `nativeTable` 在结构上不生效）。
- [ ] **on/off 交替演练**：同一份库反复切换开关、跨 undo/redo、跨引擎互读，回退计数必须为 0；任何静默回退或行数差异须归因到具体 pass 后才能翻。

> **验收口径（DA221，owner 已批）**：**只翻域开关不算验收**；上述三项全部勾选后，翻默认单方可重开。

### 四、影响

- 不改代码、不改 ABI（`GN_ABI_VERSION` 仍 `0x0001_0006`）、不改 `.gbf` 布局、不改任何默认值。
- `LS-5a` / `LS-5b` / `LS-5c` 的完成状态不变（a 为 M3 关账 DA165，b 为 M2/M3 关账 DA169，c 为 DA213 关账）；三者与本条「翻默认」均为独立单，本条不把任何一片标为「已翻默认」。
- 本条只落台账；证据与基线引用 DA213/DA214 现值，未新增 run。

---

## DA216 LS-8 M0 交付与验证：开关骨架默认关、盘点证据落盘、`--admin` 合并与 scratch PR 复核（2026-12-19）

**日期**：2026-12-19　**分支**：`ls8/m0`（head `b4fd8818`）→ master `87bbacbd`（PR #11）
**状态**：`M0` 完成并已验证，M0 验证债清零；`M1`/`M2`/`M3` 仍未开工（前置 ① 未闭，见 DA148 状态注）

### 一、交付

- **开关骨架**：`Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/reloc/RelocationNativeRowSwitch.java`。
  属性 `ghidra.db.nativeRelocationRowCodec.enabled`，**默认 `false`**；只做**精确 schema 身份分类**
  （`version=6`、键名 `Index`、键型 `LongField`、6 列 `[Long,Byte,Int,Binary,Binary,String]`）。
  **产品侧零调用点**：未接 `RelocationDBAdapterV6` / `RelocationManager`，不改变任何现有路径——
  长键行仍由全局 `ghidra.db.nativeTable.*` 决定是否走 `NativeTableStorage`，`0x33` 地址索引仍由
  `ghidra.db.nativeL2IndexRow` 决定是否走 `NativeIndexFieldIterator`（片设计 §3.5 方案 A、§3.2 缝矩阵）。
- **单测**：`Ghidra/Framework/SoftwareModeling/src/test/java/ghidra/program/database/reloc/RelocationNativeRowSwitchTest.java`，
  **7 个用例**：属性名锁定、默认关 + 绑定点惰性、显式 true/false、trim 与垃圾值、
  与 LS-5 三开关及 `nativeTable` 互不牵连、生产 schema 命中、近似 schema 六反例（含正对照）。
  **口径订正**：M0 交付报告曾记「8 个用例」，系把反例用例内的正对照断言误计为独立用例；
  `grep -c '@Test'` = 7，**以 7 为准**。
- **盘点证据**：`docs/programdb/evidence/ls8-m0/20261219-inventory/report.md`——表簇 schema（6 列 + flags 位域）、
  键形状（`0x03` 主表 / `0x33` 索引）、两语料行数（13,234 / 36,700）、读缝 R1–R6、索引维护写缝 W1–W5
  （`0x33` 已在 `FieldIndexTable.nativeWriter()` 的 routed 列表内）、写路径与事件 W6–W10；
  每项标 `已验证` / `代码已读` / `未验证`，并给出 `M1` npp 预演就绪表（工具面就绪、执行面缺 4 项）。
- **无 ABI / 默认值改动**：未新增导出，`GN_ABI_VERSION` 仍 `0x0001_0006`（`native/ghidra-native/src/lib.rs:64`）；
  LS-5 三开关（`nativeDataTypeRowCodec` / `nativeDataTypeLeafRowCodec` / `nativeDataTypeSignatureRowCodec`）源码零改动。

### 二、合并路径：0 check 与 `--admin`

- PR #11（`ls8/m0`）：GitHub 对该 fork **暂停 Actions**——16 个 `ls5-*`/`ls5c-*` 临时 workflow 变成
  `disabled_manually`，只有核心 5 个 workflow 仍 active，导致该 PR 上 **0 个 check**。
- 经用户授权，以 `--admin` 合并到 master `87bbacbd`（merge commit `Merge pull request #11 from StandonJoyner/ls8/m0`）；
  **合并树与 PR head `b4fd8818` 一致**（admin 合并没有改动内容）。

### 三、事后验证：scratch PR #12

- 目的：在 Actions 受限、#11 零 check 的情况下补回被跳过的门禁。做法＝另开 **scratch PR #12**
  （分支 `chore/ls8-m0-verify`，**只新增临时 workflow**，不改产品代码、不改台账）。
- 结果：**三项 check 全绿**（含 `mem-regression` **151/0/0/0**）；
  `RelocationNativeRowSwitchTest` **7/7** 通过；`compileJava` 与 `compileTestJava` 均通过。
- 收尾：PR #12 **已 close、未合并**；分支 `chore/ls8-m0-verify` 已删除。**Actions 已恢复可用**。

### 四、结论与影响

1. **M0 验证债已清**：开关的默认值、分类身份与独立性由 7 个用例背书；编译面由 `compileJava`/`compileTestJava` 背书；
   `mem-regression` 151/0/0/0 说明内存域回归不受影响。
2. **7 个用例为准**（不是 8）：后续引用一律按 `RelocationNativeRowSwitchTest` 7/7。
3. **16 个 `ls5-*`/`ls5c-*` 临时 workflow 未删除**——本轮只恢复 Actions 可用性，是否清理另议；
   #11 的「0 check」由这批 workflow 被禁用放大，后续 PR 应先确认必需 check 真的会产出，再决定是否合并。
4. 本条只落台账与状态：不改代码、不改 ABI/默认值/`.gbf` 布局；`M1`/`M2`/`M3` 状态不变
   （`M1` 仅 npp 预演可做、`M2`/`M3` 等前置 ① 闭，见片设计 §2.3）。

---

## DA217 LS-8 M1 npp 预演与 oracle 修正：旧口径 26/6 → 新口径 32/32、`-StoredKeys` 显式开关（2026-12-19）

**日期**：2026-12-19　**分支**：`ls8/storedkeys-oracle` → master `dc59d232`（PR #13）
**状态**：`M1` npp 预演**完成、未关账**（① 未闭、shell32 缺、语料版本待定）

### 一、预演

- CI 生成 npp 基线（**v8.9.9.1**，exe **8,594,928 B** / `5518AD65…390C`），在**同一个 `.gbf`** 上做新旧口径对比：
  - 旧 oracle 口径：**26 PASS / 6 FAIL**；
  - 新口径：**32/32 PASS**；
  - 六张 `0x34` 表的 `keyfnv` 与 `reader` 在两种口径下**相等**；
  - `0x33` 两表 **MATCH（13,388 / 4,426）**。

### 二、定性：6 条 FAIL 是 oracle 口径错，不是内核读错

- 根因：`TableRawDigest` 旧口径用**裸 `StringField` 字节**算摘要，而生产索引存的是 `IndexField` 的**存储编码**
  （**4 B 前缀 + 值 + pk**）——对变长列两者必然不等。
- 证据：探针 9 表 `VERDICT` = **6 ENCODING / 2 MATCH / 1 EMPTY，`order=0`**——6 张失败表全部落在编码差异上，
  顺序维度无偏差（`order=0`）。

### 三、修正

- 工具侧 PR #13 合并到 `dc59d232`：`TableRawDigest` 增加 **`-StoredKeys`**（脚本参数）与 **`storedkeys`**
  作为**显式开关**；**旧口径默认不变**（不传即旧行为，不影响既有 `M1` 证据的可重放性）。
- 守卫：`RESULT: PASS tables=22 digests=33 absent=1`。

### 四、边界（已写进片设计 §2.2 / §4.3 的证据口径）

1. **语料版本**：v8.9.9.1 为 **13,388 行**，参考语料 13,234 行——行数随版本漂移，跨版本不可直接比。
2. **库指纹不可复现**：`.gbf` 三次重建**同为 19,726,336 B 但 sha 各不相同**，固定指纹 `A432278C…` 在 CI
   不可复现 ⇒ `M1` 证据只能**同文件两腿对拍**（同一 `db-sha256`），`bytes`/sha 只作参考标注、不作门禁。

### 五、状态与结论

- `M1` **npp 预演完成、不关账**：① 未闭（shell32 零证据）、shell32 语料缺、语料版本待定。
- `base-tests` **429 记为基础设施**问题（非本片引入、不计入 `M1` 判据）。
- 本条只落台账与片设计状态（§2.2、§4.1、§4.3、§5.4）：不改代码、不改 ABI/默认值/`.gbf` 布局。

---

## DA218 LS-8 M1 语料 pin（npp v8.9.8.1）与判据修正：33/33 PASS、整文件指纹退出判据（2026-12-19）

**日期**：2026-12-19　**基线**：`a9645704`
**状态**：`M1` 在**正确语料**上预演完成、**仍不关账**（① 缺 shell32，`A12` 搁置）

### 一、语料 pin

- **npp v8.9.8.1**：分发包 zip sha256 `beddf554…f414`（与官方 checksums 一致）；可执行文件 **8,546,288 B** / `c52c9ed2…b3cf`。
- 该版本使 `Relocations` 回到 **13,234 行**，与参考语料一致；前一轮的 v8.9.9.1（13,388 行）属**错 corpus**。

### 二、内容对齐（run `50505702741`）

- 关键索引表行数：`Relocations#0` **13,234**、`Symbols#0` **11,484**、`Comment History#0` **4,399**。
- `BigRefList_20000000003fcfa0` 存在且 **1,707 键**。
- 22 个基名展开为 **34 张索引表**；`Symbols#9` 为 0 行，按 `absent` 丢弃。

### 三、对拍结果

- 旧 oracle 口径：**27 PASS / 6 FAIL**（仍是同六张 `0x34`）。
- 新口径（`-StoredKeys`）：**33/33 PASS**；守卫 `RESULT: PASS tables=22 digests=34 absent=0`；
  `KEYFNV_B_VS_A_READER` **33/33**；`0x33` 两表仍 **MATCH**。
- ⇒ DA217 的定性（6 条 FAIL 是 oracle 编码口径错、非内核读错）在正确语料上被复现并清零。

### 四、整文件指纹与判据修正

- 本轮 `.gbf`：**19,890,176 B / `43d46f57…` / `ABCE02A3…`**；参考：**19,922,944 B / `f6c7a05c…` / `A432278C…`**，**差 −32,768 B**。
- 结合 DA217 的「三次重建同字节数、内容不同」，结论：**`.gbf` 无字节级确定性**。
- ⇒ **`M1` 判据改为：表数 / 行数 / 逐键 `keyfnv` / 逐体 `bodyfnv` digest**；**不再用整文件 sha 或固定 `bytes` 做门禁**；
  整文件指纹只作同一次运行内两腿配对的标识（片设计 §4.2 判据 4 与 §4.3 指纹条已同步修正）。

### 五、scratch gate 假红

- 本轮 scratch gate 出现**假红**：门禁脚本沿用旧语料的期望固定串，与 pin 后的语料不匹配，**不作为缺陷登记**。
- 后续 `M1` 门禁应按语料动态推导期望（尚未改造，见片设计 §5.4 第 9 条）。

### 六、状态

- `M0` 已完成并验证（DA216）。
- `M1`：**在正确语料上预演完成，但不关账**——① 仍缺 shell32（`A12` 搁置）。
- 本条只落台账与片设计状态：不改代码、不改 ABI/默认值/`.gbf` 布局。

---

## DA219 `LS-6` Function 域 `M0` 准入补齐：片设计 + 契约 §10.7 草案 + 盘点；六条中 ①⑤ 未闭、`M1` 不开工（2026-12-20）

**日期**：2026-12-20　**基线**：`d125fc992c1b07b5a0bbae717170ce3ac7307d46`（PR #16 `db46/batch3` 合并提交，DB 批次 2/3 已合入；首次交付基线为 `f66379a6`，本版已 rebase 复检）
**状态**：`LS-6` 仍是**候选**，本单只做 `M0`（docs-only）；`M1` 未开工。**不改产品代码、不建分支、不推送、不改 ABI、不改 `.gbf` 布局、不改任何开关默认。**
**编号**：`DA219`。收号自检（2026-12-20，`d125fc99`）：`decision-log*.md` 内最大正式号为 `DA218`（`DA214`–`DA218` 为最新连续段），`DA219`/`DA220`/`DA221` 均未被占用（`git grep` 全库确认；早前 `DA935` 的命中是 sha256 十六进制串，不是条目号）；DB 批次 2/3 未追加 DA 条目 ⇒ 按 `STAGE-INDEX.md` §6.1 规则 1 取首个空闲号 `DA219`。

### 一、背景

入口裁定 `LS5C-M1-ENTRY-ADJUDICATION.md`（sha256 `91b4c63d74100db630c63bd1aa0c585975756c5984bee972fa33bd966f2b296b`）§5 裁定：
`LS-5c` 已关账、`LS-8` 硬等 shell32，按 §4 顺序下一片是 `LS-6`，但**无一片满足 `STAGE-INDEX.md` §3 六条可开工 `M1`**。
owner 据此裁决「现在启动 `LS-6` `M0`（准入补齐），不做任何 `M1` 下沉」，并给出四条边界口径（见 §二）。
本单把 `M0` 的文档面一次补齐，并把与 `LS-3`、`LS-5c` 的边界写死。

### 二、owner 裁决落字（2026-12-20）

1. **启动 `LS-6` `M0`，不做任何 `M1` 下沉**：本单只产出片设计、契约草案、盘点、台账回填、停车/回滚与基线钉死步骤。
2. **不接受 npp-only 关账**：shell32 缺口照实记为遗留；`M0` 的语料与证据可先以 npp v8.9.8.1（DA218 pin）为准，
   shell32 语料版本/sha256 未 pin 之前，`M1` 只能预演、不得关账。
3. **`Function Data.key = symbolID` 与 `LS-3` 删除级联的边界**：本片**不迁移删除级联**，只做行编解码与读路径对齐；
   边界写入片设计 §1.6「不含」栏与 §2.5。
4. **`Function Tags` / `Function Tag Map` 是否留本片**：经实际落盘与引用证据裁定**留在本片**，且**不是「瞬态/非落盘表」**——
   两表惰性建表（`FunctionTagAdapterV0.java:136-141`、`FunctionTagMappingAdapterV0.java:171-176`），
   建后落盘，当前树内**没有**删除这两张表的代码（注释「destroyed when possible」无实现）；「瞬态」只指
   `dbRestored` 时刷新 `Table` 句柄（`FunctionTagAdapterV0.java:143-146`）。依据见片设计 §2.4 与盘点 §5.2。
5. **开关名** `ghidra.db.nativeFunctionRowCodec.enabled`，默认 `false`；**骨架本单不落**，必须在 DB 批次 2 合并之后
   再提交（批次 2/3 已随 `d125fc99` 合入，前置已满足；片设计 §3.8、§6.2/§6.3）。

### 三、落点

1. 新增片设计 `docs/programdb/design/l2-slice-function-design.md`：四表范围、三类清单（§1.3/§1.4/§1.5）、
   六条判据现状（§2.1）、两条键来源（§1.2）、标签表裁定（§2.4）、`LS-3`/`LS-5c` 边界（§2.5/§2.6）、
   读/写/索引缝（§3.3–§3.5）、事件面（§1.4）、`M0`–`M3` 与五条出口（§4）、停车/回滚/未验证（§5）、
   交付形态与基线钉死步骤（§6）。
2. 新增盘点 `docs/programdb/evidence/ls6-m0/20261220-inventory/report.md`：四表 schema 逐列、`0x03` 形态确认、
   两语料表数/行数/digest（含 npp 全分析 9,423 行既有摘要与 `-noanalysis` 缺口）、索引 backing tables 清单、
   非长键与「瞬态」表清单、逐表 digest 差分对做法、验证状态总表、未跑项。
3. 契约追加 **§10.7 草案**（`docs/programdb/rust-core-boundary-contract.md`）：范围、7 条不变量、5 条证据口径、
   7 条停车条件、回退栏。
4. `STAGE-INDEX.md`：§4 第 5 行「前置」列与 §4.1 `LS-6` 行状态回填（只回填状态与路径，不改判据口径）。
5. 本条追加于 `decision-log-da153-slices.md`；`decision-log.md` 全局索引增行。

### 四、六条判据现状（`STAGE-INDEX.md` §3）

| # | 判据 | 判定 | 缺口 / 依据 |
|---|---|---|---|
| ① | 存储侧先就位 + 差分证据 | **未闭** | 无 `LS-6` 立目的逐表 digest 差分对；`Thunk Functions#0` 只有 LS-4 `M1` 前 `reader=unsupported` 快照；shell32 语料未 pin |
| ② | `L1′` 删除前提 | 满足 | DA85；可开关回退、不改 `.gbf` |
| ③ | 门禁有结论 | 满足 | DA65 PASS；native 锚点以 `M1` 动工前复跑为准（本次 `d125fc99` 实测 DB 638/6/0/30、SM 1196/0/0/4） |
| ④ | 片内三类清单 | **部分闭** | 三类清单已落片设计 §1.3–§1.5；契约 §10.7 仍是草案，`M1` 前定稿 |
| ⑤ | 大语料判据 | **部分（未闭）** | `Function Data` 8,351/32,134 行有行；`Thunk Functions` 0/169；标签两表两语料 absent；无 digest 对 |
| ⑥ | 回滚与停车条件 | 满足（本单落字） | 片设计 §5.2/§5.3 |

⇒ **`M1` 不具备开工条件**（①④⑤ 未闭）。与 `LS-8` 同形：`M0` 做满、`M1` 只能 npp 预演、`M2`/`M3` 硬等 ①。

### 五、域内结构性事实（本单新钉，`M1` 前不得改写）

1. **两种键来源**：`Function Data`/`Thunk Functions` 行键 = `symbolID`（不走 `Table.getKey()`/`allocKey`），
   标签两表行键 = `Table.getKey()`。内核不得为前两表引入键分配。
2. **删除级联不迁**：`FunctionSymbol.delete → doRemoveFunction → removeFunctionRecord` 编排留 Java；
   本片只碰行级 `deleteRecord`。
3. **标签两表是落盘表**（惰性建表、无毁表代码），故仍在片内，行等价用构造负载兜底；
   若 `M1` 实测出毁表路径，按停车条件 4 停下重裁。
4. **四表全为长键 `0x03`**，两个索引兄弟 `0x33` 不含 Byte 分量 ⇒ DA213 §7.1.3 的 `0x30`/`0x80` 债务本片不触发，
   但仍写进停车条件（不得把带界定位当作已等价）。

### 六、不动的东西

- 不改产品代码、不建分支、不推送；文档以 patch 交付，基线 `d125fc99`，`git apply --check` 通过（首次交付基线 `f66379a6`，本版 rebase 复检）。
- 不改 ABI（`GN_ABI_VERSION` 保持 `0x0001_0006`）、不改 `.gbf` 布局、不改任何开关默认（DA215）。
- 不钉最终基线：`:DB:test` 638/6/0/30 与 `:SoftwareModeling:test` 1196/0/0/4 是本次 `d125fc99` 实测，
  **以 `M1` 动工前复跑为准**（片设计 §6.2/§6.3）。
- 不顺手订正 `LS-5c` 的两处文档债（契约 §5 旧状态、片设计 §5 旧读数），另议。

### 七、未决

1. `LS-6` 是否立项、何时发号（本单只做 `M0`）。
2. worktree/分支名是否按 §6.1 登记 `l2/function`（本单不建分支，故未登记）。
3. shell32 语料 pin 与 `A12` 排期（决定 ① 何时闭、`M1` 能否关账）。
4. 开关骨架与单测的落地时点（须在批次 2 合并之后）。

### 八、`M0` 完成回填（2026-12-20，PR #22）

- `M0` **已完成**：文档面（片设计、契约 §10.7 草案、盘点，见 §三）与开关骨架均已落地。
- 开关骨架：`FunctionNativeRowSwitch`（`Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/function/FunctionNativeRowSwitch.java`）
  随 PR #22 合入 master（合并提交 `0e1ad113`），属性 `ghidra.db.nativeFunctionRowCodec.enabled`，默认 `false`；
  产品代码零调用点，仅 `FunctionNativeRowSwitchTest`（4 个用例）引用。
- 同批台账回填：§六 记的「契约 §5 `LS-5c` 旧状态」文档债已订正（契约 §5 该行改为已关账，DA213/PR #6–#9）；
  片设计 §5 旧读数仍按 §六 另议。
- 本节只回填 `M0` 状态：`LS-6` 仍为候选、`M1` 仍不放行（①④⑤ 未闭），§四/§六/§七的其余表述不变。

---

## DA220 DB46 native 残项归零与基线钉正：DB 46→0（2026-12-20）

**日期**：2026-12-20　**基线**：`d0665be682bb74f0c9864b68bd42d144e0d48d06`（PR #20 `db46/batch6` 合并提交，新 master）
**实测**：CI native 全量 run `50551039309`，head `861bbfcc`；`:DB:test` **641/0/0/30**、`:SoftwareModeling:test` **1196/0/0/3**（takes/failures/errors/skipped）。
**状态**：docs-only 收口记录与基线重钉；不改产品代码、不建分支、不推送、不改 ABI、不改 `.gbf` 布局、不改任何开关默认。
**编号**：`DA220`。收号自检（2026-12-20，`d0665be6`）：`decision-log*.md` 内最大正式号为 `DA219`，`DA220` 未被占用。

### 一、结论

1. DA205 登记的 46 条 `:DB:test` native 残项（DA213/DA214 时口径 `DB 630/46/30`）已全部转绿：
   失败集 `gone=46`、`new=0`；终态 `:DB:test` **641/0/0/30**。
2. 630→641 净增 11 个 `takes`，来自六批新增回归用例（`NativeIndexRowRoutingTest`、`NativeIndexRowStreamTest`、
   内核 `tests.rs` 等）；没有删除或改名失败用例来凑数。DB 的 30 条 skip 是既有跳过，不是失败。
3. `:SoftwareModeling:test` **1196/0/0/3**。3 条 skip 均为源码 `@Ignore`：
   `dsPIC30FAssemblyTest#testAssemble_clr_b_W4`、`x86AssemblyTest#testAssemble_ADD_ECX_mEBX_n0x8m`、
   `CharsetInfoManagerTest#generateCharsetInfoFile`。第 4 条 `SignatureClusterProductWiringDiffTest#productWiringLegsAndNoJvmReadAgree`
   的跳过条件是 `assumeTrue(dbdump != null)`，本批 `dbdump` 存在、实跑 PASSED，故 skip 4→3。
4. 基线重钉：以 `d0665be6` 口径 **641/0/0/30** 与 **1196/0/0/3** 取代 DA219 在 `d125fc99` 记的
   `638/6/0/30` 与 `1196/0/0/4`；旧值在 `STAGE-INDEX.md`、契约 §10.7、片设计 §6.3 作历史保留，不覆盖 DA219 条目正文。
5. **本条不放行 `LS-6` `M1`**：DB 46→0 只清掉 DB 侧的非退化/失败集条件；`LS-6` 的 ①（自有逐表 digest 差分对）
   与 ⑤（shell32 语料 pin）仍未闭。`LS-8`/`A12` 那条线与本单无关，状态不变。

### 二、六批根因与结果

| 批次 | 合入 | 根因 | 修复落点 | DB 失败 |
|---|---|---|---|---|
| 1 | PR #14 `f66379a6` | 内核 `KeyOrder::for_key_type` 无 `0x35` 与 `0x70`–`0x76` 条目，退化为无符号字节序；索引树按 Java 字段序写入，点查/下降落错叶 | `NativeIndexFieldIterator.isRoutableKeyType` 拒绝 `0x35`/`0x70`–`0x76`；`FieldIndexTable` 四入口 `refusesUnmappedKeyOrder()` 统一回退 Java；同批修 `NativeCodeRowCodecTest` 的 `@Before` 双开关（DA206/G10） | 46→30 |
| 2 | PR #15 `0fe2bf44` | `NativePrimaryKeyIterator` 折返（next→previous、previous→next）交出邻居行；Java `FieldIndexTable.PrimaryKeyIterator` 折返重复当前行 | 折返状态机改 repeat-current；`FieldIndexTable` 与内核 `field_iter.rs` 未改，无 `.so` 重建、无 ABI 变更 | 30→23 |
| 3 | PR #16 `d125fc99` | 内核无 `0x37`（`IndexField(FixedField10, Long)`）键序，落 `KeyOrder::unsigned()` | `isRoutableKeyType` 加入 `0x37`；四个入口同一门控；`refusesUnmappedKeyOrder` javadoc 同步 | 23→6 |
| 4 | PR #18 `e1ab41cf` | **真实内核缺陷**：native field-key 写侧 interior root 分裂生成新根时，新根左孩子写成当前叶 `cur_leaf_id`，不是刚分裂出的左半 interior ⇒ 旧根其余分支整棵不可达（1000 行只剩 589 行、411 键全表扫不到、73/100 采样点查 0 行） | `engine.rs fieldkey_write_in` 增 `up_left_id` 跟踪；新根左孩子指向分裂后的左半节点；`tests.rs` 新增 16 字符变长键复现 | 6→4 |
| 5 | PR #19 `a04791a5` | 三处：活跃 Java 迭代器在 kernel 维护写后不重定位（`:891` 第一层）；RC-3 原生索引值流只读、`delete()` 无下落；RC-4 原生索引写绕过 Java 行写致 backing index `stored-count=0` | `Table.noteNativeWrite()` 补 `modCount`；`NativeFallbackFieldIterator.delete()` 重建 Java 迭代器、重放已交出事件后委托 Java `FieldIndexTable.IndexFieldIterator#delete()`；`Table.adjustRecordCountFromNative(delta)` 同步记录数（`FieldIndexTable.tryNativeMaintain` 调用） | 4→2 |
| 6 | PR #20 `d0665be6` | **真实内核缺陷**：`fieldkey_write_in` delete 祖先循环先 `if child_idx != 0 { break; }` 再更新分隔键；非最左 child 的 `parent.key[child_idx]` 保留已删除键，后续下降落错叶 | 先写 `parent.key[child_idx]`，再按 `child_idx != 0` 停止上行；`tests.rs` 新增 `fieldkey_delete_separators`（`0x34` 200 键满叶） | 2→0 |

> PR #17 `52c3fde0` 是 DA219 的 `docs/ls6-m0` 文档单，不属六批；批次 4/5 分别为 #18/#19，批次 6 为 #20。

### 三、口径说明：批次 4/6 是真实内核缺陷，不是口径收敛

1. **批次 4**：修复前，用与 Java 测试同一条随机流在内核复现得到 `rows=589 expected=1000`、`keys absent=411`、
   点查 100 个采样行 73 个返回 0 行；留下的键长度全部 `>= 4+41+8`。这是「行已不在树的可达部分」，
   不是比较口径、断言阈值或索引语义问题；修复后全量恢复。
2. **批次 6**：删除非最左叶首键后，父分隔键仍指向已删除键；Java `FieldInterior::find_child_floor` 依赖
   `child.getKey(0)` 作为分隔键，后续点查/迭代下降会落错叶。修复后 `DBIndexedTableTest#testRecordIteratorDelete:891`
   与 `#testIndexFieldIteratorDelete:980` 同时转绿。这是页层一致性缺陷，不可能通过门控或计数调整收敛。
3. 两批都未改 `isRoutableKeyType` 门控表、未改测试断言、未把失败改写成 skip，且都只动 `engine.rs`/`tests.rs`
   （批次 4 另含复现用例），符合「真实内核缺陷」的判定。
4. 对照：批次 1–3 的性质是「路由门控/折返语义对齐」——把内核尚未映射键序的形状退回 Java，
   降低 native 覆盖面；批次 5 是 Java 侧记账与回退编排（`modCount`/RC-3/`recordCount`），也不是测试口径调整。

### 四、基线钉正落点

| 文件 | 落点 | 处理 |
|---|---|---|
| `docs/programdb/STAGE-INDEX.md` | §4.1 `LS-6` 行状态列 | 追加 `d0665be6` 重钉读数；DA219 旧值作历史保留 |
| `docs/programdb/rust-core-boundary-contract.md` | §10.7 证据口径第 5 条 | 锚点改 `641/0/0/30` / `1196/0/0/3`，DA219 旧值下移为历史行 |
| `docs/programdb/design/l2-slice-function-design.md` | §6.3 复检记录 | 新增 `d0665be6` 重钉段并改「基线锚点」行；§0/§2.1 ③/§4.2 第 5 条/§6.2 第 5 步的旧读数是 DA219 历史正文，不覆盖 |

后续 `LS-6` `M1` 动工前仍须复跑；数字若变化，先重钉基线再引用。

### 五、边界与未改

1. **不改 DA206/LS-2 收口状态**：`NativeCodeRowCodecTest` 随本轮回绿，但 DA206 的解除属 LS-2 收口单；
   本条只引用其为批次 1 的开关修复来源，不替 LS-2 改判。
2. **不放行 `LS-6` `M1`**：①⑤ 未闭（无 `LS-6` 立目的逐表 digest 差分对、shell32 版本/sha 未 pin）；
   DB 基线转绿不等于 `LS-6` 入口条件满足。
3. **`LS-8`/`A12` 与本单无关**：`LS-8` `M1` 仍等 shell32 语料与 `A12`（DA217/DA218），本条不改其状态。
4. 不改 `GN_ABI_VERSION`（仍 `0x0001_0006`）、不改 `.gbf` 布局、不改任何开关默认（DA215）。
5. 不顺手订正 `LS-5c` 的两处文档债（契约 §5 旧状态、片设计 §5 旧读数）。

### 六、交付与不动的东西

- docs-only 补丁，基线 `d0665be6`，`git apply --check` 通过；不改产品代码、不 push、不建分支、不动工作树。
- 文件哈希与行数由交付目录 `SHA256SUMS` 与 `REPORT.md` 给出；本条不内嵌哈希，避免写入后自我失效。

### 七、未决

1. `LS-6` ①⑤ 何时闭（shell32 语料 pin 与 `A12` 排期）。
2. DA206/LS-2 的条件收口是否随本轮 DB 全绿解除，另单裁决。

---

## DA-待定-ls7 `LS-7` References 域 `M0` 准入补齐：片设计 + 契约 §10.8 草案 + 盘点；六条中 ①⑤ 未闭、`M1` 不开工（2026-12-20）

**日期**：2026-12-20　**基线**：`84238e0d91c0c2fb18daa6d9954ec73a36c24a8d`（`master`）
**状态**：`LS-7` 仍是**候选**，本单只做 `M0`（docs-only）；`M1` 未开工。**不改产品代码、不建分支、不推送、不改 ABI、不改 `.gbf` 布局、不改任何开关默认、不落开关骨架。**
**编号**：`DA-待定-ls7`。收号自检（2026-12-20，`84238e0d`）：`decision-log*.md` 内最大正式号为 **`DA220`**，`DA221` 及以后未被占用；按 `STAGE-INDEX.md` §6.1 规则 1（分支/未推送单先写 `DA-待定-<片>`，合入 master 时统一发号）使用待定号，首个可用号记为 `DA221`。

### 一、依据与边界

1. 依据：DA148（`LS-7` 登记为候选，**须在 `LS-6` 之后**；「动态 BigRefList 所有权须先裁定」）、
   `STAGE-INDEX.md` §4 第 6 行与 §4.1 `LS-7` 行（范围 = `FROM REFS`/`TO REFS`/`BigRefList_*` + `ReferenceDBManager`，
   事件 9 类）、DA85（可开关回退 + 不改 `.gbf`）、DA220（native 基线 641/0/0/30、1196/0/0/3）。
2. 本单边界（owner 2026-12-20 指令）：**只做 `M0`**——不声明 `M1` 可开工、不写代码、不动 `LS-1`–`LS-6` 已关账内容、
   不做判断类裁定（Settings 四表、`LS-9`/`LS-10`/`LS-11` 去留、翻默认一律不碰）。

### 二、落点

1. 新增片设计 `docs/programdb/design/l2-slice-references-design.md`：三族表范围（§1.1）、三种键来源（§1.2）、
   manager/adapter 清单（§1.3）、事件 9 类（§1.4）、记录编码面（§1.5）、非目标（§1.6）、六条判据现状（§2.1）、
   既有证据（§2.2）、台账缺口（§2.3）、动态表所有权选项（§2.4）、读取路径（§3）、`M0`–`M3`（§4）、
   边界/风险/停车/回滚/未验证（§5）、开关建议（§6）、交付与基线钉死（§7）。
2. 新增盘点 `docs/programdb/evidence/ls7-m0/20261220-inventory/report.md`：三族 schema 逐列、键形与动态表命名、
   两语料表数/行数、索引 backing tables、既有 digest（**不是** `LS-7` 立目）、读缝/写缝、逐表 digest 对做法、
   验证状态总表、未跑项。
3. 契约追加 **§10.8 草案**：范围 4 条、不变量 7 条、证据口径 5 条、停车条件 8 条、回退栏。
4. `STAGE-INDEX.md`：§4 第 6 行（范围/前置）与 §4.1 `LS-7` 行状态回填（只回填状态与路径，不改判据口径）。
5. 本条追加于 `decision-log-da153-slices.md`；`decision-log.md` 的「未发号条目」段由 3 条改为 4 条。

### 三、六条判据现状（`STAGE-INDEX.md` §3）

| # | 判据 | 判定 | 缺口 / 依据 |
|---|---|---|---|
| ① | 存储侧先就位 + 差分证据 | **未闭** | 无 `LS-7` 立目逐表 digest 差分对；`BigRefList_*#0` 只有 LS-4 `M1` 前 `reader=unsupported` 快照；shell32 未 pin |
| ② | `L1′` 删除前提 | 满足 | DA85；可开关回退、不改 `.gbf` |
| ③ | 门禁有结论 | 满足 | DA65 PASS；锚点以 `M1` 动工前复跑为准（`84238e0d` 口径 DB 641/0/0/30、SM 1196/0/0/3，DA220） |
| ④ | 片内三类清单 | **部分闭** | 三类清单已落片设计 §1.3–§1.5；契约 §10.8 仍是草案，`M1` 前定稿 |
| ⑤ | 大语料判据 | **部分（未闭）** | 两语料有行（快照合计 52,688 / 127,855）；无 digest 对；`BigRefList_*` 张数随语料变（1 vs 5） |
| ⑥ | 回滚与停车条件 | 满足（本单落字） | 片设计 §5.3/§5.4 |

⇒ **`M1` 不具备开工条件**（①⑤ 未闭），且 §2.4 动态表所有权未裁定。

### 四、域内结构性事实（本单新钉，`M1` 前不得改写）

1. **三种键来源**：`FROM REFS`/`TO REFS` 行键 = `AddressMap` 地址长键（K1）；`BigRefList_*` 行键 =
   `table.getMaxKey()+1`（K2）；blob 内 `symbolID` 是他表键。三者都不是 `Table.getKey()`，内核不得分配/校验/重编号。
2. **行体两形态**：`Ref Data` 非 NULL = 小列表 blob；**NULL = 大列表哨兵**，真数据在按地址键命名的动态表
   （`FromAdapterV0.java:61-64`、`BigRefListV0.java:108-110`、`:460-470`）。内核不得把 NULL 当空列表。
3. **动态表生命周期与行操作耦合**：`>=1700` 触发建表并改写主行为 NULL（`RefList.java:29`、`:94-105`），
   清空走 `deleteAll` + `deleteTable`（`BigRefListV0.java:337-343`）；所有权待裁定（§五.2）。
4. **事件 9 类中 4 类跨域**：`SYMBOL_ASSOCIATION_*`（`:1241`/`:1250`）归 `LS-3`、`EXTERNAL_ENTRY_*`（`:1553`/`:1557`）
   归外部管理域；本片沿用「行写下沉、事件留壳」，与 a/b/c、`LS-6`、`LS-8` 的**同一已知偏差**，留待 T2。
5. **表族比台账多一族**：代码有 `FromBigRefList_<hex>`（`BigRefListV0.java:122-125`），两语料 absent，
   全 `docs/` 零命中（§五.1）。

### 五、台账歧义与待裁（**本单不裁定**）

1. **`FromBigRefList_*` 未点名**：`STAGE-INDEX.md` §4/§4.1 只写 `BigRefList_*`；本单在片设计 §1.1/§2.3 与
   `STAGE-INDEX.md` §4 第 6 行按代码证据补记该族（两语料未出现），是否正式入范围由 owner 立项时定。
2. **动态表所有权**：A（行归内核、建/毁表留 Java）/ B（下沉建毁表）/ C（`BigRefList_*` 整族出片），
   片设计 §2.4 已列影响与风险；本单不选。
3. **语料 pin**：npp 沿用 v8.9.8.1（exe 8,546,288 B / `C52C9ED2…B3CF`，DA218）；
   **shell32 只知 `bytes=8306176`，版本与 sha256 未 pin（未取证）**；2026-12-09 快照所用 npp 版本未单独 pin，
   故片设计 §1.1 的行数只作快照读数，`M1` 必须 pin 后复跑。
4. **既有 digest 口径**：`FROM REFS` 128,286 行有 Java↔Rust digest 对
   （`evidence/l1-tables/20261208-0224-table-report-scale/`，`6b35…/be2e…`），但属**全分析**口径、
   不是 `LS-7` 立目；`TO REFS` 与 6 张 `BigRefList_*` 无 digest。不得据此宣称 ① 已闭。

### 六、不动的东西

- 不改产品代码、不建分支、不推送；文档以 patch 交付，基线 `84238e0d`，`git apply --check` 通过。
- 不改 ABI（`GN_ABI_VERSION` 保持 `0x0001_0006`）、不改 `.gbf` 布局、不改任何开关默认（DA215）。
- **不落开关骨架**：`ghidra.db.nativeReferenceRowCodec.enabled`（默认 `false`）只写进片设计 §6 与契约 §10.8 回退栏，
  单测/分类器由后续实施单提交。
- 不钉最终基线：`84238e0d` 口径 641/0/0/30 与 1196/0/0/3 是本次引用值，**以 `M1` 动工前复跑为准**（片设计 §7.2）。
- 不声明 `M1` 可开工、不替 owner 裁定 §五 的四项。

### 七、未决

1. `LS-7` 是否立项、何时发号（本单只做 `M0`；首个可用正式号 `DA221`）。
2. 动态表所有权 A/B/C（片设计 §2.4）。
3. `FromBigRefList_*` 是否正式入范围（§五.1）。
4. shell32 语料 pin 与 `A12` 排期（决定 ① 何时闭、`M1` 能否关账）。
5. `LS-6` 关账时点（DA148 的排序依赖）。
6. 开关骨架与单测的落地时点。

> **编号追记（2026-12-20，DA221）**：`DA221` 已由同批裁决单占用；本 `M0` 条目合入 master 时**首个可用正式号改为 `DA222`**。原「首个可用 `DA221`」作历史保留。

> **状态追记（2026-12-22，DA231）**：`LS-7` `M1` 已由 `DA231` 关账；本条 `M0` 的待发号状态由 `DA231` 承接（正式号 `DA231`）。原「候选 / `M1` 未开工 / 待发号」表述作历史保留。

---

## DA221 台账落账：`LS-7` 所有权与 `FromBigRefList_*`、`LS-5d`、双账本、余片去留、A13 签收、技术债顺序与文档债一次清（2026-12-20）

**日期**：2026-12-20　**基线**：`fd1732ea98e56182080848e7cab440f9a7ebbf54`（`master`）
**状态**：docs-only；owner 已批 8 项（决策 2–9）全部落账。不改产品代码、不建分支、不推送、不改 ABI（`GN_ABI_VERSION` 保持 `0x0001_0006`）、不改 `.gbf` 布局、不改任何开关默认。历史条目正文不改；本单明确要求改写的 DA215 §三与 `LS-8` 片设计 §4.2 按裁定改写并留注。
**编号**：`DA221`。收号自检（2026-12-20，`fd1732ea`）：`decision-log*.md` 内最大正式号为 `DA220`，`DA221` 未被占用。

### 一、owner 已批（决策 2–9）

| # | 结论 | 落点 |
|---|---|---|
| 2 | `LS-7`：`FromBigRefList_*` 入片；动态表所有权选 **A**（行下沉、建毁表留 Java，不扩 ABI）；4 类跨域事件沿用「行写下沉、事件留壳」，在 `t1-target-spec.md` §9.2 统一登记一条 T1 例外（不逐片登记） | `design/l2-slice-references-design.md` §1.1/§1.6/§2.1/§2.3/§2.4；`t1-target-spec.md` §9.2.4；`STAGE-INDEX.md` §4/§4.1 |
| 3 | `LS-5`：Settings 单列 **`LS-5d`**（新增编号与最小片设计桩，声明归属 `LS-5` 本片）；翻默认维持不翻；DA215 §三 三项前置改写为可勾选解冻清单，并写明「只翻域开关不算验收」 | 新增 `design/l2-slice-datatype-settings-design.md`；`STAGE-INDEX.md` §2/§4/§4.1；DA215 §三；`l2-slice-datatype-design.md` / `l2-slice-datatype-signature-design.md` 的 Settings 指向 |
| 4 | **双账本**：片收口与 T1 §5.2 域完成分开记；`LS-1` 记「片收口（DA202）」，内存域完成单列挂 C2i–C2m；`STAGE-INDEX.md` 写明规则适用于后续各片 | `t1-target-spec.md` §5.2；`STAGE-INDEX.md` §4.1 双账本规则与 `LS-1` 行 |
| 5 | `LS-9`/`LS-10`/`LS-11`：`LS-10` 并入 `LS-2` 后续扩展；`LS-9` 保留候选、排 `LS-8` 之后；`LS-11` 登记「补 DWARF/PDB 语料后再定」 | `t1-target-spec.md` §5.2；`STAGE-INDEX.md` §2/§4/§4.1 |
| 6 | `A13`：签收「部分收口（写侧带登记例外）」，**默认不翻**；W3b 删除不释放另立单登记 | `STAGE-INDEX.md` §4.1 `LS-4` 行；本条 §二 |
| 7 | `LS-6`：不立项，先做 ① 的 npp 腿（已在另一单执行），台账写明「只欠 shell32 腿」 | `t1-target-spec.md` §5.2；`STAGE-INDEX.md` §4/§4.1 |
| 8 | 技术债顺序：**DBK-1 → C2 577 → DA184**；`LS-5c` 边界四项只登记、不排期 | 本条 §三/§四 |
| 9 | 文档债一次清：`LS-8` 片设计 §4.2 旧读数（630/46/30、1189/0/3 → 641/0/0/30、1196/0/0/3）；`STAGE-INDEX` 引 `t1-target-spec §9.2.4` 的断链修正；T1 §5.1 六项缺口表加「已闭」列；`STAGE-INDEX` §2 补 `LS-6`/`LS-7` 的 `M0` 完成 | 各文件对应段 |

### 二、A13 签收口径

- 签收状态：**部分收口（写侧带登记例外）**；**默认不翻**（`ghidra.db.nativeA13Write.enabled` 保持 `false`）。
- W3b「删除不释放」**另立单登记**；本单不改其归属，不宣称 A13 完成。

### 三、技术债顺序（只排序，不排期）

1. **DBK-1**（DA201：`0x35` Binary indexed key；解除＝24/24 绿）。
2. **C2 577（历史口径，见 DA224）/现行 928**（DA202：C2 剩余登记债务；现行分母＝薄壳门禁 `unexempted=928` / 36 文件，DA224 校准）。
3. **DA184**（`LS-2` 残余 8 条后续依赖）。

> **DA223 追记（2026-12-20）**：**DBK-1 已核**——`DBIndexedTableTest` 24/24 绿（run `50610549577`），但为「回退下的绿」，
> 原生 `0x35` 能力仍缺（见 DA223）；排序文字不变，顺序下一项为 **C2 577**。
>
> **DA224 追记（2026-12-20）**：**C2 分母已校准**——`577` 是 C2h 时 **5 个文件**扫描的历史口径（`c907167636`，
> `total=797 exempted=220 unexempted=577`），**不再作为分母**；现行分母为 `f22b43db` 上 **36 个文件**的 `unexempted=928`
> （Ratchet 基线条目 573、条目计数和 928）。第二项的排序位置不变，但此后引用一律写「577（历史口径，见 DA224）/现行 928」；
> 口径与复现命令见 `tools/c2-gate/README.md`。

### 四、`LS-5c` 边界四项（只登记，不排期）

按 DA213 §四：① 落盘形态偏差（`DBHandle.saveAs` 代 analyzeHeadless 工程壳）；② 夹具钉死 `Source Data Type ID` / `Source Sync Time` / `Last Change Time`；③ 产品路径写不出 `0xff` 键；④ `M1` 边界未覆盖（type-6 满叶分裂、变长记录超过约 1014 字节）。`maxKey` 不记属 §7.2 C1 既有登记，不计入本四项。

### 五、落点清单

| 文件 | 改动 |
|---|---|
| `docs/programdb/decision-log-da153-slices.md` | 本条；DA215 §三 改可勾选解冻清单；`DA-待定-ls7` 末尾编号追记 |
| `docs/programdb/decision-log.md` | 全局索引增 `DA221` 行；未发号条目说明首个可用号改 `DA222` |
| `docs/programdb/design/t1-target-spec.md` | §5.1 六项缺口表加「已闭」列；§5.2 内存/函数/引用/模块/书签等行；新增 §9.2.4 T1 例外统一登记 |
| `docs/programdb/STAGE-INDEX.md` | §2 `LS-6`/`LS-7` 的 `M0` 完成与 `LS-5d`/`LS-9`/`LS-10`/`LS-11`；§4 第 5/6/8/9/10 行；§4.1 `LS-1`/`LS-4`/`LS-5`/`LS-5d`/`LS-6`/`LS-7`/`LS-9`/`LS-10`/`LS-11` 行；新增双账本规则；断链修正 |
| `docs/programdb/design/l2-slice-references-design.md` | `FromBigRefList_*` 入片、动态表所有权选 A、事件例外落字 |
| `docs/programdb/design/l2-slice-datatype-settings-design.md` | 新增 `LS-5d` 最小片设计桩 |
| `docs/programdb/design/l2-slice-datatype-design.md` / `l2-slice-datatype-signature-design.md` | Settings 归属指向 `LS-5d` |
| `docs/programdb/design/l2-slice-relocation-design.md` | §4.2 非退化读数更新为 641/0/0/30、1196/0/0/3 |

### 六、不动与未决

- **不动**：产品代码、ABI/`GN_ABI_VERSION`、`.gbf` 布局、任何开关默认、历史条目正文（本单明确要求改写处除外）。
- **未决**：① `LS-7` 立项与 `M1`（①⑤ 未闭、shell32 语料未 pin）；② `LS-6` shell32 腿；③ `LS-5d` `M0` 与翻默认单；④ A13 W3b 另立单时点；⑤ DBK-1 / C2 577 / DA184 排期。

---

## DA222 `LS-6` ① npp 腿落账：四表差分对 1 MATCH / 2 EMPTY / 3 absent，① 只剩 shell32 腿（2026-12-20）

**日期**：2026-12-20　**基线**：`0326d493d65d6b0ffad29cff1277259146314e25`（`master`）
**状态**：docs-only；只落 `LS-6` 判据 ① 的 npp 腿结果。不改产品代码、不建分支、不推送、不改 ABI（`GN_ABI_VERSION` 保持 `0x0001_0006`）、不改 `.gbf` 布局、不改任何开关默认（DA215）。历史条目正文不改。
**编号**：`DA222`。收号自检（2026-12-20，`0326d493`）：`decision-log*.md` 内最大正式号为 `DA221`，`DA222` 未被占用；`DA-待定-ls7` 的编号追记已写明「首个可用正式号改为 `DA222`」，与本号一致。

### 一、结论

1. **① 在 npp 侧已闭**：CI run `50604385648` **PASS**，pair 退出码 **0**，artifact `ls6-npp-pair` **10,752,001 B**。
2. 四表 + 两索引兄弟的逐表差分汇总（SUMMARY）：`tables=6` / **`match=1`** / `empty=2` / `absent=3` / `diff=0` / `presence_diff=0` / `no_leg=0`。
3. `Function Data` 两腿（Java / native）均 **8,351 行**，`keyfnv` **`34bf8c80711cc210`**、`bodyfnv` **`c4853941df22c443`** 两侧相同，
   逐行 `compared=8351` / **`diffs=0`**；`dbdump --verify` **PASS**。
4. `Thunk Functions` / `Thunk Functions#0` 两腿各 **0 行**（**EMPTY**，按片设计对此零行表只验空表形状、不作行等价证据）；
   `Function Tags`、`Function Tag Map`、`Function Tag Map#0` 两腿均 **absent**。
5. `.gbf` **20,250,624 B** / `c0b9e2ed4c74289f364980c301301a14b74032fca44052a9d8fd91b33e10495f`；
   `dbdump` sha256 `5b9904732178b8d679b63e109d857a11373cd3f987cf8d990cf39c8cc24f928f`。
6. **`LS-6` 仍不立项、`M1` 不开工**：① 只剩下 shell32 腿；⑤ 的 shell32 侧与标签两表构造负载兜底同样未做。
   DA219 §四/§五的判据口径、DA220 的基线锚点均不变。

### 二、逐表结果（npp v8.9.8.1，`-noanalysis`）

| 表 | 两腿 | 判定 | 读数 |
|---|---|---|---|
| `Function Data` | Java / native | **MATCH** | 8,351 / 8,351 行；`keyfnv=34bf8c80711cc210`、`bodyfnv=c4853941df22c443` 两侧相同；`compared=8351`、`diffs=0`；`dbdump --verify` PASS |
| `Thunk Functions` | Java / native | **EMPTY** | 0 / 0 行（按片设计不作行等价证据） |
| `Thunk Functions#0` | Java / native | **EMPTY** | 0 / 0 行（索引兄弟，同上） |
| `Function Tags` | Java / native | **absent** | 两腿均无该表（惰性建表未触发） |
| `Function Tag Map` | Java / native | **absent** | 同上 |
| `Function Tag Map#0` | Java / native | **absent** | 同上（随主表惰性建） |

- 汇总：`tables=6 match=1 empty=2 absent=3 diff=0 presence_diff=0 no_leg=0`。

### 三、语料 pin

- npp **v8.9.8.1**：zip `beddf554…f225f414`；`notepad++.exe` **8,546,288 B** /
  `c52c9ed2ec6d0b5b3f243b29f2124f98db56b6ba92bb42a9af2665709464b3cf`，与 DA218 pin **一致**。
- shell32 仍未 pin（版本与 sha256），本单不处理；① 的另一腿因此无证据。

### 四、环境级事实两条（**不是**产品缺陷，本单不改代码）

1. **发行版必须自带内核 `.dll`，并在 `support/launch.properties` 追加 `nativeBufferMgr` / `nativeManaged` / `nativeMem`**，
   否则 headless 一建程序就报 native memory unavailable——C7（DA196）已删 Java 回退，缺失时不再静默降级。
   本单只登记，不改 `launch.properties`、不改发行脚本（属产品发行形态，另单处理）。
2. **本轮交付脚本有两处会在真实环境必撞**（脚本侧问题，非内核/产品缺陷）：
   - 建项目目录前未 `rm -rf` 后重建——`DefaultProjectManager` 要求目录已存在；
   - Java 腿日志前缀 `INFO  TableDigest.java> DIGEST … (GhidraScript)` 未被归一化。
   两处只登记为交付工具债，本单不修脚本。

### 五、不动的东西

- 不改产品代码、不建分支、不推送；文档以 patch 交付，基线 `0326d493`，`git apply --check` 通过。
- 不改 ABI（`GN_ABI_VERSION` 保持 `0x0001_0006`）、不改 `.gbf` 布局、不改任何开关默认（DA215）。
- 不改 DA219/DA220 历史条目正文；DA220 的 `641/0/0/30` / `1196/0/0/3` 锚点不变（本单未跑测试套件）。
- **不宣称 `LS-6` 立项、不宣称 `M1` 可开工**；① 只闭 npp 腿，②–⑥ 的状态不变。

### 六、落点

| 文件 | 改动 |
|---|---|
| `docs/programdb/decision-log-da153-slices.md` | 本条 |
| `docs/programdb/STAGE-INDEX.md` | §4 第 5 行「状态/前置」列；§4.1 `LS-6` 行状态 |
| `docs/programdb/design/l2-slice-function-design.md` | §2.2 欠项回填；§6.3 复检记录 |
| `docs/programdb/decision-log.md` | 全局索引增 `DA222` 行；未发号条目「首个可用号」顺延 |

### 七、未决

1. shell32 腿的语料 pin（版本/sha256）与 `A12` 排期——决定 ① 何时整条闭。
2. `Thunk Functions` shell32 169 行的行等价、标签两表构造负载兜底（⑤ 的剩余面）。
3. `LS-6` 立项时点与 `M1` 开工（须 ① 双语料闭）。

---

## DA223 DBK-1 复核落账：`DBIndexedTableTest` 24/24 绿但为「回退下的绿」，原生 `0x35` 能力仍缺（2026-12-20）

**日期**：2026-12-20　**基线**：`d9fa33dc8e28c991a66fe6742ee549070385d804`（`master`，PR #26 `docs/da222` 合并提交）
**状态**：docs-only；只落 DBK-1 的复核结果与可复跑工具。不改产品代码、不建分支、不推送、不改 ABI（`GN_ABI_VERSION` 保持 `0x0001_0006`）、不改 `.gbf` 布局、不改任何开关默认（DA215）。历史条目正文不改。
**编号**：`DA223`。收号自检（2026-12-20，`d9fa33dc`）：`decision-log*.md` 内最大正式号为 `DA222`，`DA223` 未被占用；与 DA222 之后首个可用号一致。

### 一、结论

1. **24/24 绿成立**：run <https://github.com/StandonJoyner/ghidra/actions/runs/50610549577>（success，head `aec566a8`，约 5 min），
   artifact `dbk1-verify` **13,654 B**；`db.DBIndexedTableTest` **tests=24 failures=0 errors=0 skipped=0**，
   24 条逐例 PASS（名单见 `24-cases.tsv`）。
2. **不是全 Java 空绿**：探针正控 `DBK1_POSITIVE_CONTROL_POINT_QUERIES_DELTA=1` 证明同一 JVM 内可路由的 `0x33`
   点查确由内核作答，原生 DLL 已生效。
3. **但 `0x35` 仍不可路由**：`DBK1_IS_ROUTABLE_0x35=false`、`DBK1_UNSUPPORTED_DELTA=1`、
   `DBK1_SERVED_ROWS_DELTA=0`、`DBK1_POINT_QUERIES_DELTA=0`、`DBK1_FALLBACK_WARNINGS_DELTA=0`；
   breakdown 两行 `REASON key_order_unmapped count=1`、`COLUMN dbk1bin#0 reason=key_order_unmapped count=1`。
4. **定性：回退下的绿**。`KeyOrder::for_key_type` 无 `0x35`、`compare_var_keys` 仍字符串序 ⇒
   DBK-1 的「解除＝24/24 绿」按字面已满足，但**终态「Var-key family 支持二进制键」未满足，原生 Binary 索引读能力仍缺**。
5. 债务顺序随之更新：**DBK-1 已核**，下一项 **C2 577**（DA221 §三 只排序不排期，不改它的排序）。

### 二、探针原文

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

### 三、工具与证据入库

| 路径 | 内容 |
|---|---|
| `docs/programdb/tools/dbk1-verify/ci-dbk1-verify.yml` | 复核 workflow；触发**只有 `workflow_dispatch`**（无 push 触发），检出固定 `d9fa33dc` |
| `docs/programdb/tools/dbk1-verify/Dbk1BreakdownProbeTest.java` | 正控 + `0x35` 归因探针（`REASON`/`COLUMN` breakdown） |
| `docs/programdb/tools/dbk1-verify/README.md` | 默认分支前置、scratch 复跑口径、正控与 `0x35` 期望值、artifact 名 |
| `docs/programdb/evidence/dbk1-verify/20261220/REPORT.md` | 本轮复核报告 |
| `docs/programdb/evidence/dbk1-verify/20261220/24-cases.tsv` | 24 例逐例名单与依据（**源文件原样**；`local_run_2026-12-20` 列是跑前状态 `NOT_RUN`，本轮结果以 run 为准） |
| `docs/programdb/evidence/dbk1-verify/20261220/MANIFEST.md` | run 链接、artifact 名与大小、探针原文、artifact 内未入库的日志/XML 清单 |

### 四、DBK-1 状态

- **复核状态**：已核（`STAGE-INDEX.md` `LS-1` 行由「登记修复单元、不声称已修」改为「已证：24/24 绿（回退），原生 `0x35` 能力仍缺」）。
- **解除条件**（DA201：`DBIndexedTableTest` 24/24 绿）：**按字面已满足**。
- **终态**（DA201：`key_shape` 返回 `Var{pk_len:Some(8)}` 且 Var-key family 支持二进制键）：**未满足**——
  `KeyOrder` 无 `0x35`、`compare_var_keys` 仍字符串序、`NativeIndexFieldIterator.isRoutableKeyType(0x35)` 为 false、
  `FieldIndexTable.refusesUnmappedKeyOrder()` 在碰内核前返回。
- 因此 **DBK-1 不按「已修复」关账**：本次只关闭「是否 24/24 绿」这一问，原生 Binary 索引读仍是缺口，
  需要另立内核单元（键序 + 二进制比较）才能改终态。

### 五、不动的东西

- 不改产品代码/测试/开关默认/ABI/`.gbf` 布局；不把 scratch 的 push 触发带进 master。
- 不改 DA201/DA220/DA221 历史条目正文；DA221 §三 只在末尾追加 DA223 追记，不改原排序文字。
- **不宣称 DBK-1 已修复、不宣称 `0x35` 原生读已落地**；24/24 绿不得当作原生能力证据。

### 六、未决

1. 原生 `0x35` 键序与 `BinaryField` 逐字节比较是否单独立项（DBK-1 内核单元）。
2. scratch 复跑所用临时 push 触发 workflow 的清理时点（不得进 master）。
3. `C2 577` 的排期（DA221 §三 顺序下一项）。

---

## DA224 C2 门禁分母校准：`577` 只作历史口径，现行分母 `928 / 36 文件`（2026-12-20）

**日期**：2026-12-20　**基线**：`f22b43db0a6ca400ed15db200e618c601d7ffece`（`master`，PR #27 `docs/da223` 合并提交）
**状态**：docs-only；只校准口径与补复现说明。**不改**门禁脚本、豁免表、Ratchet 基线、产品代码、测试、ABI（`GN_ABI_VERSION` 保持 `0x0001_0006`）、`.gbf` 布局与任何开关默认；未建分支、未 push。
**编号**：`DA224`。收号自检（2026-12-20，`f22b43db`）：`decision-log*.md` 内最大正式号为 `DA223`，`DA224` 未被占用；与 `decision-log.md` 索引「首个可用号」一致。

### 一、结论

1. **现行分母＝`928`**：`f22b43db` 上实跑门禁得 `SUMMARY total=929 exempted=1 unexempted=928 r8PublicOracle=0 unclassified=0 files=36 registerEntries=4 staleEntries=3`，`RESULT FAIL`，exit 1。连跑 7 次（Full ×5 / Ratchet ×2）读数逐字相同。
2. **Ratchet 基线条目＝`573`**：`thin-shell-baseline.json` 的 `entryCount=573`、`entries` 573 条、`sum(entries[].count)=928`；`-Mode Ratchet` 输出 `RATCHET new=0 grown=0 stale=0 unexempted=928 baseline=573`，exit 0。**573 是键数，不是命中数。**
3. **`577` 是历史口径**：C2h 提交 `c907167636` 上 5 个文件的 `total=797 exempted=220 unexempted=577 files=5 registerEntries=10 staleEntries=0`（本单按 §四 复现，与 DA193 记录逐字一致）。**`577` 不再作为分母**，此后只作历史台账号。
4. **两个数不可相减/相除**：范围 5→36 文件、豁免抵扣 220→1 条、同名 owner 被 Mode B 拆成 `*Base/*Wire/*Handle`；`928` 不是「`577` 长大了」。
5. `928` 亦**不等于 C2 全量债务**：36 文件含 LS-2/LS-4 邻近面，其中 C2 原始 5 文件同名 owner 家族今天为 **`total=626` / `unexempted=625`**，其余 **303** 条不属 577 的原范围。

### 二、两个分母的定义与差异归因

| 口径 | 读数 | 提交 | 扫描集合 |
|---|---|---|---|
| 577 | `total=797 exempted=220 unexempted=577 files=5` | `c907167636` | 5 个写死的源文件 |
| 928 | `total=929 exempted=1 unexempted=928 files=36` | `f22b43db` | `mem/**/*.java` 32 + 3 个 DB 桥类 + `db.Table`（R8-only） |

差异三条机制（详见 `tools/c2-gate/README.md` §3）：

1. **扫描集合目录级化**：新增文件自动进集合、未分类文件直接 FAIL（脚本 `:79-91`、`:513-521`）；今天是 36 文件，含 adapter/FileBytes/事件/子块等 LS-2/LS-4 邻近面。
2. **豁免表缩水**：`registerEntries` 10→4（C2-01..C2-05 与 C2-10 已按 C7 收口删除）、`exempted` 220→1（仅 C2-08 抵 1 条）、`staleEntries` 0→3（C2-06/07/09 因 `MemoryMapDB.java`/`MemoryBlockDB.java` 改名到 `*Base.java`、basename 不再匹配而失效）。
3. **文件拆分**：`MemoryMapDB` 311→`3+253+1`、`MemoryBlockDB` 193→`4+155`、`AdapterV3` 46→`2+48+2`、`NativeMemoryView` 214→158、`JavaMemBlockStructureOracle` 33→0（已移至测试树）。原 4 文件 `total` 764→626 为真实缩小；`unexempted` 577→625 的 +48 来自豁免抵扣消失，不是新增回退。

### 三、台账写法（本单起适用）

- 写 **`C2 577（历史口径，见 DA224）/现行 928`**；不再单独写 `C2 577` 作为进度/债务分母。
- 禁止：`928 − 577`/`928 ÷ 577` 当增长或进度；把 `573` 当命中数；把 `928` 整体当 C2；用 `577` 的历史分桶派工。
- 降分母只走「内核下沉 / owner 签字的豁免登记」，不改规则口径、不删豁免行假绿。

### 四、复现

```bash
# 现行分母（仓库根，exit 1）
pwsh -NoProfile -File docs/programdb/tools/check-thin-shell.ps1 \
  -Root /workspace/ghidra-mgtxldfs -ReportPath /tmp/c2gate/run1-full.log
# exit 1
# SUMMARY total=929 exempted=1 unexempted=928 r8PublicOracle=0 unclassified=0 files=36 registerEntries=4 staleEntries=3
# RATCHET（exit 0，基线条目 573）
pwsh -NoProfile -File docs/programdb/tools/check-thin-shell.ps1 \
  -Root /workspace/ghidra-mgtxldfs -Mode Ratchet -ReportPath /tmp/c2gate/ratchet1.log
# RATCHET new=0 grown=0 stale=0 unexempted=928 baseline=573

# 历史 577（须另克隆上游，工作区为浅克隆；Linux 需按 tools/c2-gate/README.md §5.3 补 basename）
git -C /tmp/ghidra-up checkout --detach c907167636
pwsh -NoProfile -File /tmp/c2gate/hist-check.shim.ps1 -Root /tmp/ghidra-up -ReportPath /tmp/c2gate/hist-577-shim.log
# SUMMARY total=797 exempted=220 unexempted=577 r8PublicOracle=0 unclassified=0 files=5 registerEntries=10 staleEntries=0
# BY_RULE R1=286 R2=87 R3=104 R4=44 R5=48 R7=228
```

- 本环境（Linux 沙箱）系统无 `pwsh`，用 PowerShell 7.4.6 官方 tar 包临时执行；tar sha256 `6f601520…e157561`。
- 历史脚本在 Linux 上按反斜杠全路径取文件名，直接跑会得 `exempted=0 / unexempted=797`；补
  `$fileName = [System.IO.Path]::GetFileName(($rel -replace '\\','/'))` 后复现 577。**这是脚本跨平台差异，不是产品问题，本次不改仓库脚本。**
- 脚本/豁免表/基线 sha256、逐文件与逐规则明细、7 次跑的稳定性记录见 `docs/programdb/tools/c2-gate/README.md` §8。

### 五、落点

| 文件 | 改动 |
|---|---|
| `docs/programdb/tools/c2-gate/README.md` | 新增：两个分母定义、差异归因、各自复现命令、现行分母判定、`577` 退役结论 |
| `docs/programdb/decision-log-da153-slices.md` | 本条；DA221 §三 第 2 项改写为「`C2 577（历史口径，见 DA224）/现行 928`」并追加 DA224 追记 |
| `docs/programdb/decision-log.md` | 全局索引增 `DA224` 行；未发号条目「首个可用号」顺延 `DA225` |
| `docs/programdb/STAGE-INDEX.md` | §4.1 `LS-1` 状态单元格 C2 落点写法；§4.1 追加 DA224 更新块 |

### 六、不动与未决

- **不动**：`check-thin-shell.ps1`、`thin-shell-exemptions.md`、`thin-shell-baseline.json`（未刷新）、产品代码/测试、ABI、`.gbf` 布局、开关默认；不改 DA193/DA202/DA221/DA223 正文（DA221 §三 按本条要求改写并留追记）。
- **未决**：① `staleEntries=3` 的重键或删行（须 owner 签字，属豁免表漂移）；② `registerEntries=4` 只抵 1 条的覆盖率问题；③ 现行 928 中 303 条 LS-2/LS-4 邻近面是否单列口径；④ `C2` 债务的排期（DA221 §三 顺序不变）。

---

## DA225 C2 内核批 B1–B4 落账：门禁 `928 → 857`，减量按四批 gate-delta 记账（2026-12-20）

**日期**：2026-12-20　**基线**：`666f2c2f96944690d18aa49672a1b7d0a53a7236`（`master`，PR #35 `c2/b4` 合并提交）
**状态**：docs + 一个**按需** workflow（`.github/workflows/slow-subset.yml`，只挂 `workflow_dispatch`，不进 PR 门禁）。不改门禁脚本、豁免表、Ratchet 基线、产品代码、测试、ABI（`GN_ABI_VERSION` 保持 `0x0001_0006`）、`.gbf` 布局与任何开关默认；不改现有四项 check 的触发与判据；未 push。
**编号**：`DA225`。收号自检（2026-12-20，`666f2c2f`）：`decision-log*.md` 内最大正式号为 `DA224`，`DA225` 未被占用；与 `decision-log.md` 索引「首个可用号」一致。

### 一、结论（口径先钉死）

1. **C2 内核面只报门禁绝对数 `857`**（现行口径，36 文件）。`146` 是任务清单层面的条数，与门禁 `unexempted` 不是同一把尺子：**不得写「146 条已清」**，也不得把 `146` 与 `857` 相减/相除（同 DA224 §6 对 `577`/`928` 的禁止项）。
2. 减量只能按四批 gate-delta 逐批读：**B1 −36 / B2 −19 / B3 −14 / B4 −2，合计 −71**（928 − 71 = 857）。任何「一共清了多少」的说法必须能落到这四行。
3. **Ratchet 基线与命中数分开看**：命中数 928 → 857；基线 573 → 560 → 556 → 555 → 555（B4 不动）。基线是 `file`/`owner`/`rule` 键数，不是命中数（DA224 §2）。
4. **停项是批准边界，不是缺陷**：B3 的 K04 FileBytes 影子 10 条、B4 的 26 条都按条款停在原地，逐条原因在各自 REPORT。
5. **C2 内核组收口在 857，那 26 条不再往下推**（owner 裁定，本单落）：12 条地址空间/overlay → 重归属 `LS-2`；3 条 mapped 反查 → 登记为 `LS-2` 待接（产品侧从未调 `gn_mem_mapped_register`）；2 条 C11 克隆形态 → C11 待办；其余 9 条逐条点名归位（§四），**不写「其他」**。

### 二、四批台账

| 批次 | PR | 合并后 `master` | 落地形状（全部 append-only） | 门禁 `unexempted` | Ratchet 基线 |
|---|---|---|---|---|---|
| **B1** | #30 | `fe9199b9` | `gn_mem_search_open/step/close` + `gn_mem_get_multibyte` | 928 → **892**（−36） | 573 → 560 |
| **B2** | #33 | `e38b7799` | `gn_mem_route_probe` + `gn_mem_set_span_projection` | 892 → **873**（−19） | 560 → 556 |
| **B3** | #34 | `f3d7789e` | K02/K03 写侧 + `gn_mem_put_multibyte`（单元素、7 参数）+ `gn_mem_write_probe` | 873 → **859**（−14） | 556 → 555 |
| **B4** | #35 | `666f2c2f` | `gn_mem_struct_fit`（区间准入；0 结构体 / 0 新错误码） | 859 → **857**（−2） | 555 → 555（不动） |

- **B1 / `cursor-driver` 角色落地**：显式注释 `// c2-role: cursor-driver`；该角色**只覆盖 R1/R2/R3/R7**，R4/R5/R6/R8 永不覆盖；**未标记的行照旧计债**。B1 新增接线 48 条全部带标记（`total=941`、`roleMarked=48`、`unexempted=892`，审计恒等式 `total = exempted + roleMarked + unexempted`），因此 −36 是「K06 21 + K07 15 的簇信用」在净额上的体现，不是新增接线被免债。
- **B2 的 −19 拆法**：Ratchet `new=9 / grown=0 / stale=13`（删 13 键、加 9 键、3 键计数下调）；新增的 16 条命中不是 16 行新代码（含搬家/改名与失败文案迁移，见 B2 REPORT §4）。
- **B4 的一处前提性改动**：测试 seam `init()` 由 `pushNativeAddrIndex()` 改为 `initializeBlocks()`（装块表 + 推索引），使结构准入由内核索引回答时索引与块表同代；不改任何创建/读写语义（B4 REPORT §3.1）。

### 三、B3 停项（写侧条款，10 条，归 `LS-2`）

- 条数：`fileBytesModified` 2 + `refreshFileBytesAfterNativeWrite` 8 = **10**。
- 判据（写侧条款「FileBytes 影子和跨块写若牵动 Java 侧变更通知/回滚，先停下说明」）：这 10 条不是字节裁定，而是内核写完之后 Java `FileBytes` 影子链的**重建与变更通知**（`FileBytesAdapterV0` 读行 → `FileBytes.refresh` 重建节点表；`fileBytesModified` 把用到该 FileBytes 的块标脏）。下沉要求内核持有 FileBytes 的行/节点模型，等于接管影子链的回滚/通知契约，**属扩语义**。
- 因此记为 **批准边界，不是缺陷**；`triage §6` 已把 FileBytes 生命周期判归 `LS-2`，本单只记归属，不记缺陷。

### 四、B4 停项（26 条，逐条归位）

C2 内核组在此收口：以下 26 条**不再往下推进内核**，按 owner 裁定逐条归位（行号取自当前 `MemoryMapDBBase.java`，逐条「为什么不能下沉」见 `docs/programdb/evidence/rust-core/c2/C2-B4/REPORT.md` §4.2）。

| # | 归属 | 条数 | 行 / 方法 | 裁定 |
|---|---|---:|---|---|
| 1 | **`LS-2`（重归属）** | **12** | 1401 / 1442 / 1418 / 1492 / 1522 / 1563 / 1650 / 2766 / 2792 / 2797 / 2805 / 2807（`createInitializedBlockBody`、`createUninitializedBlockBody`、`createBitMappedBlockBody`、`createByteMappedBlockBody`、`moveBlockBody`、`removeBlockBody`、`checkRange`） | 地址空间 / overlay 模型；判据同 `triage §6` 对 overlay 命名 3 条（「地址空间 / Program 模型 → `LS-2`」），已记入 `STAGE-INDEX.md` §4.1 `LS-2` 行 |
| 2 | **`LS-2`（待接）** | 3 | 2842 `getMappedIntersection`；2874 / 2888 `getMappedRange` | mapped 反查：产品侧**从未调用** `gn_mem_mapped_register`（内核只落了 `gn_mem_mapped_unmap`），接通需要产品侧先有注册调用点，登记为 `LS-2` 待接 |
| 3 | **C11（待办）** | 2 | 1608 / 1610 `createBlockBody`（`block.isMapped()` / `getType() == BYTE_MAPPED`） | 映射克隆：落点 `MemoryMapDBAdapterV3Base.createBlock`，须 C11 owner 同意给 `gn_mem_struct_add_block` 增「从源块克隆」形态 |
| 4 | **`LS-2`（Code 域）** | 2 | 3121 / 3124 `checkRangeForInstructions` | 指令冲突判定（`CodeManager.getInstructionContaining`），属 Code 域，不在内存内核 |
| 5 | 留壳：JVM 对象身份 | 2 | 1759 `!(block instanceof MemoryBlockDB)`；1763 `memMap != this` | JVM 对象身份闸，T1 不迁 |
| 6 | 留壳：调用方参数对象 | 1 | 1555 `!byteMappingScheme.isOneToOneMapping()` | `ByteMappingScheme` 是调用方给的 Java 参数对象，内核没有该对象 |
| 7 | 留壳：取消语义 | 1 | 1397 `monitor != null && is != null` | `TaskMonitor` 包装，与 DA200「线程/取消留调用方」同口径 |
| 8 | 留壳：join 入参顺序 | 1 | 1713 `blockOne.getStart().compareTo(blockTwo.getStart()) > 0` | 内核 join 要求有序入参，两个 Java 块对象的先后由调用方规整 |
| 9 | 留壳：名称策略 | 1 | 1592 `!Memory.isValidMemoryBlockName(name)` | 命名规则属 Program 模型（`Memory`），内核无名字规则 |
| 10 | `c2-gate` 规则校准 | 1 | 3000 `newSize < 0 \|\| newSize > MAX_BINARY_SIZE` | 纯边界检查；R1 因 `\|\|` 无法归类（与 B2 记录的 2 条同因），归门禁规则校准，不是内核缺口 |

合计 `12 + 3 + 2 + 2 + 2 + 1 + 1 + 1 + 1 + 1 = 26`：出内存内核 **19 条**（`LS-2` 12、`LS-2` 待接 3、C11 2、Code 域 2），留壳/归类 **7 条**。**没有一条写成「其他」**。

B4 REPORT §7 的三问由本条裁定：第 1 问 mapped 反查 → `LS-2` 待接；第 2 问 `createBlockBody` 映射克隆 → C11 待办；第 3 问 overlay / 地址空间 12 条 → `LS-2` 重归属。

### 五、全程不变项

- **ABI**：`GN_ABI_VERSION` 全程 `0x0001_0006`，四批全部 append-only（不改既有结构布局/签名/错误码/语义）。
- **`mem-regression`**：每批 `151/0/0/0`。
- **JVM 侧门禁**：`roleMarked` 恒 48、`staleRoleMarkers` 恒 0（B2–B4 新增标记 0 条；B4 的两条下沉行未新增标记）。
- **构建面**：未改任何开关默认、未改 `.gbf` 布局、未新增 exemption 登记行。

### 六、`test.slow` 结构性盲区（按需 workflow 补，不进 PR 门禁）

- 盲区：`MemoryManagerTest#testCreateOverlayBlock` 在 `Ghidra/Features/Base/src/test.slow/java/`，属 `integrationTest` 源集；**四项 check 都不编译该源集**，所以它在门禁里既不红也不绿——这是**结构性盲区，不是「通过」**。
- 本批临时用 xvfb 补跑一次通过（run `50644885558`），**未纳入门禁**，不得当作门禁证据引用。
- 处置（owner 裁定，本单落地）：新增 **`.github/workflows/slow-subset.yml`**，**只挂 `workflow_dispatch`**（不加 `push`/`pull_request`，不设 required check），跑
  `xvfb-run -a ./gradlew :Base:integrationTest --tests 'ghidra.program.database.mem.MemoryManagerTest'`，
  JDK 25、native 内核构建、`fetchDependencies` 与两个 init 脚本步骤与 `mem-regression` 同源。
- 口径：**按需运行，不阻断 PR**。它只把「跑过没跑过」变成可复跑记录，不改变四项 check 的门禁判据，也不把 `test.slow` 计入任何分母。

### 七、落点

| 文件 | 改动 |
|---|---|
| `docs/programdb/decision-log-da153-slices.md` | 本条 |
| `docs/programdb/decision-log.md` | 全局索引增 `DA225` 行；未发号条目「首个可用号」顺延 `DA226` |
| `docs/programdb/STAGE-INDEX.md` | §4.1 `LS-1` 行 C2 债务写法改「`unexempted=928 → 857`（B1–B4）」；`LS-2` 行追记 12 条重归属 + 3 条 mapped 待接；§4.1 追加 DA225 更新块 |
| `docs/programdb/tools/c2-gate/README.md` | 补「现行 857」一句并同步 §6 写法模板 `928→857`；登记 `slow-subset.yml` 口径（按需、不阻断 PR） |
| `.github/workflows/slow-subset.yml` | 新增：只挂 `workflow_dispatch` 的 `test.slow` 子集 runner（`xvfb-run -a`，`MemoryManagerTest`），不进 PR 门禁 |

### 八、不动与未决

- **不动**：`check-thin-shell.ps1`、`thin-shell-exemptions.md`、`thin-shell-baseline.json`（未刷新）、产品代码/测试/ABI/`.gbf`/开关默认；不改四项 check 的触发与 required 设置；不改 DA199/DA202/DA221/DA224 等历史条目正文。
- **未决**：
  1. `LS-2` 待接的 3 条 mapped 反查：产品侧注册调用点（`gn_mem_mapped_register`）由谁先接、接在哪个路径。
  2. C11 克隆形态 2 条：C11 owner 是否同意给 `gn_mem_struct_add_block` 增「从源块克隆」形态。
  3. `LS-2` 的 12 条重归属后的排期与验收口径（本单只重归属，不排期、不改 `LS-2` 判据）。
  4. `K09–K12` 与 K04 余下 7 条（`checkFileBytesRange` 2 / `deleteFileBytes` 1 / `inUse` 2 / `getLayeredFileBytes` 2）未动。
  5. `slow-subset.yml` 的 flaky/超时口径与是否需要固定种子语料（本单只给按需入口，不给门禁承诺）。
  6. Ratchet 基线刷新时点：B1/B2/B3 合并时各刷一次（560/556/555），B4 `new=0` 无需刷新；本单未刷新。

---

## DA-待定-ls5d `LS-5d` DataType Settings 四表 `M0` 准入补齐：片设计 + 契约 §10.9 草案；六条中 ①⑤ 未闭、`M1` 不开工（2026-12-21）

**日期**：2026-12-21　**基线**：`a5998154edffdf3e1d6e6dd5b857da6ac0c8acd1`（`master`）
**状态**：`LS-5d` 仍是**登记、未立项**（DA221），本单只做 `M0`（docs-only）；`M1` 未开工。**不改产品代码、不建分支、不推送、不改 ABI、不改 `.gbf` 布局、不改任何开关默认、不落开关骨架。**
**编号**：`DA-待定-ls5d`。收号自检（2026-12-21，`a5998154`）：`decision-log*.md` 内最大正式号为 **`DA225`**（C2 内核 B1–B4 落账单），`DA226` 及以后未被占用；按 `STAGE-INDEX.md` §6.1 规则 1（分支/未推送单先写 `DA-待定-<片>`，合入 master 时统一发号）使用待定号，首个可用号记为 `DA226`。

### 一、依据与边界

1. 依据：DA221（Settings 四表自 `LS-5` 单列为 `LS-5d`，归属 `LS-5` 本片、不另立业务域）、DA148（`LS-5` 登记）、
   DA157/DA165（`LS-5a`）、DA167/DA169（`LS-5b`）、DA170/DA213（`LS-5c`，§10.5 明写 Settings 不在其义务内）、
   DA85（可开关回退 + 不改 `.gbf`）、DA158（`nativeL2IndexRow` 默认 `true`）、DA214/DA215（基线口径、本轮不翻默认）、
   DA220（DB `641/0/0/30`、SM `1196/0/0/3`）、DA222（npp 语料 pin 复核）。
2. 本单边界（owner 2026-12-21 指令）：**只做 `M0`**——不声明 `M1` 可开工、不写代码、不落开关骨架、
   不翻任何默认、不动 `LS-8`/`LS-6`/`LS-7` 的台账、不改历史 DA 正文。
3. **与 DA215 的关系**：DA215 裁「本轮不翻默认」；本片只回答「**能不能开工**」这一准入问题，
   不碰默认值（含本片建议开关与全局三开关），不改事件产生位置。

### 二、落点

1. `docs/programdb/design/l2-slice-datatype-settings-design.md`：由 43 行桩补成完整片设计——
   表簇（§1.1）、键语义（§1.2）、manager/adapter 清单（§1.3）、事件/undo 面（§1.4）、记录编码面（§1.5）、
   非目标（§1.6）、六条判据现状（§2.1）、既有证据（§2.2）、相邻片边界（§2.3）、台账口径（§2.4）、
   读取路径（§3）、`M0`–`M3`（§4）、边界/风险/停车/回滚/未验证（§5）、开关建议（§6）、交付与基线钉死（§7）。
2. 契约追加 **§10.9 草案**（`docs/programdb/rust-core-boundary-contract.md`，§10.8 之后）：
   范围 5 条、不变量 8 条、证据口径 5 条、停车条件 10 条、回退栏。
3. `STAGE-INDEX.md`：§2 的 `LS-5` 行括注（`LS-5d` `M0` 已完成）、§4.1 `LS-5d` 行状态回填、§4.1 追加更新块。
   只回填状态与路径，不改判据口径，不改 `LS-6`/`LS-7`/`LS-8` 条目。
4. 本条追加于 `decision-log-da153-slices.md` 尾部；`decision-log.md` 的「未发号条目」段由 4 条改为 5 条。

### 三、六条判据现状（`STAGE-INDEX.md` §3）

| # | 判据 | 判定 | 缺口 / 依据 |
|---|---|---|---|
| ① | 存储侧先就位 + 差分证据 | **未闭** | 四表两语料 `reader=ok`、全分析口径已 `engine=native`，但无 `LS-5d` 立目逐表 digest 对；两张 `#0` 只有 LS-4 `M1` 前 `unsupported` 快照 |
| ② | `L1′` 删除前提 | 满足 | DA85；可开关回退、不改 `.gbf` |
| ③ | 门禁有结论 | 满足 | DA65 PASS；锚点以 `M1` 动工前复跑为准（DA220 口径 DB 641/0/0/30、SM 1196/0/0/3） |
| ④ | 片内三类清单 | **部分闭** | 三类清单已落片设计 §1.3–§1.5；契约 §10.9 仍是草案，`M1` 前定稿 |
| ⑤ | 大语料判据 | **未闭** | **四表两语料 `-noanalysis` 全 0 行** ⇒ 行等价无真实行可判；全分析读数（2/1/4193/1）不可判；无 digest 对；shell32 未 pin |
| ⑥ | 回滚与停车条件 | 满足（本单落字） | 片设计 §5.3/§5.4 |

⇒ **`M1` 不具备开工条件**（①⑤ 未闭）。本单不宣布「准予立项/准予开工」。

### 四、域内结构性事实（本单新钉，`M1` 前不得改写）

1. **四表 = 4 主 + 2 索引兄弟，名表无 `#0`**：主表 `createTable(name, V1_SETTINGS_SCHEMA, new int[]{0})`
   （`SettingsDBAdapterV1.java:66-69`）带 `AssociationID` 索引兄弟；名表 `createTable(name, V1_NAME_TABLE_SCHEMA)`
   不带索引数组（`:70-71`），语料侧两张名表后也确实没有 `key=51` 条目。本片共 **6 条物理条目**。
2. **键语义两条**：**K1** 主表行键 = `Table.getKey()`（`maxKey+1`，空表 0，`:99`、`db/Table.java:1049-1074`）；
   **K2** 名表行键 = `Math.max(1, Table.getKey())` + `(short)` 截断，`1..32766`（`:195`、`:202-203`、`:196-199`），
   且名表行**只增不删**（`:122-140` 只删主行）。
3. **`AssociationID` 三源混合**：`datatype_id`（`DataTypeSettingsDB.java:196-209`）、**组件行键**
   （`DataTypeComponentDB.java:529/538/547/554`，与数据类型设置同一张 `Default Settings`）、
   地址长键（`ProgramBasedDataTypeManagerDB.java:292`、`:329-331`）。组件行键与 `datatype_id` 数值上可重合，
   故内核**不得**解释该列、不得加唯一性校验。
4. **0 行是空 BTree 不是缺表**：四表在 `initializeAdapters` 即建（`DataTypeManagerDB.java:310-422`，Settings 在 `:382`），
   写入惰性；`Instance Settings` 只在 `addrMap != null` 时附加创建（`ProgramBasedDataTypeManagerDB.java:71-76`）。
5. **既有证据的口径边界**：`-noanalysis` 两语料 0 行；npp 全分析 62 表 / 57 `engine=native` 中四表为
   `2 / 1 / 4193 / 1`（`evidence/l1-tables/20261208-0148-table-report-analysis/headless.log:278-279,290-291`）。
   后者只作「缝已覆盖」的存在性证据，**不可判**（DA27 §4、DA90），不得当行等价判据。
6. **事件面只有 1 类、2 个发出点**（`DATA_TYPE_SETTING_CHANGED`，`ProgramDataTypeManager.java:87-90`、`:177-184`），
   是本轮各片中最窄的一个；仍沿用「行写下沉、事件留壳」。

### 五、未闭项与未决

1. **①⑤ 未闭**（§三）：无逐表 digest 对；两张 `#0` 的 `unsupported` 快照早于 LS-4 `M1`；四表 0 行。
2. **语料 pin**：npp 沿用 v8.9.8.1（exe 8,546,288 B / `c52c9ed2…b3cf`，DA218/DA222）；
   **shell32 只知 `bytes=8306176`，版本与 sha256 未 pin**；2026-12-09 快照所用 npp 版本未单独 pin，
   故片设计 §1.1 的 `-noanalysis` 行数只作快照读数，`M1` 必须 pin 后复跑。
3. **开关骨架与单测**：建议名 `ghidra.db.nativeSettingsRowCodec.enabled`（默认 `false`）只写进片设计 §6 与
   契约 §10.9 回退栏，分类器/单测由后续实施单提交。
4. **`LS-5d` 是否立项、何时发号**：本单只做 `M0`；首个可用正式号 `DA226`。条目标题用待定名，合入时发号。
5. **全分析 4193 行 `Instance Settings` 的 association 分布**（是否全为地址键、有无 `0`/负键）未统计。
6. **组件 settings 删除后是否残留 association 行**：代码无显式清理路径，未取证（本片不改，仅登记）。

### 六、不动的东西

- 不改产品代码、不建分支、不推送；文档以 patch 交付，基线 `a5998154`，`git apply --check` 通过。
- 不改 ABI（`GN_ABI_VERSION` 保持 `0x0001_0006`）、不改 `.gbf` 布局、不改任何开关默认（DA215）。
- **不落开关骨架**：`ghidra.db.nativeSettingsRowCodec.enabled` 只有建议与命名理由，无代码。
- 不钉最终基线：DA220 口径 641/0/0/30 与 1196/0/0/3 是本次引用值，**以 `M1` 动工前复跑为准**（片设计 §7.2）。
- 不碰 `LS-8`/`LS-6`/`LS-7` 的台账条目与历史 DA 正文；不改 `STAGE-INDEX` §4 第 4 行的 19 张表计数口径。

> **编号追记（2026-12-21，DA226）**：`DA226` 已由「A12 换第二语料 + ① 证据落账」单占用；本 `M0` 条目合入 master 时**首个可用正式号改为 `DA227`**。原「首个可用 `DA226`」作历史保留。

---

## DA226 A12 换第二语料（Node.js v22.24.0 win-x64 `node.exe`）与 ① 证据落账：19 表全 MATCH、索引表只到 digest 级（2026-12-21）

**日期**：2026-12-21　**基线**：`9ed693688f434399c029f21f86a9b33f5a7631bb`（`master`）
**状态**：`A12` 由「暂不排期」改为「已以 `node.exe` 替代完成」；`LS-8` 前置 ① 记「已闭（`node.exe`）」。本单 **docs-only**，不改代码/ABI/`.gbf` 布局/开关默认，不改历史 DA 正文，不删 shell32 证据。
**编号**：`DA226`。收号自检（2026-12-21，`9ed69368`）：`decision-log*.md` 内最大正式号为 `DA225`（2026-12-20 C2 内核 B1–B4 落账单），`DA226` 未被占用；与 `decision-log.md` 索引「首个可用号」一致。

### 一、事实

#### 1. 语料（第二语料由 `shell32.dll` 换为 `node.exe`）

| 项 | 值 |
|---|---|
| 发行版 | Node.js **v22.24.0 win-x64**（下载源 `nodejs.org`） |
| 分发包 | zip **35,732,120 B** / sha256 `4263b6f7…e3366` |
| 解出二进制 | `node.exe` **87,428,936 B** / sha256 `f691be79…ca825` |
| 校验 | zip 与 exe 均与官方 `SHASUMS256.txt` 一致 |

- shell32 那条线按 **STOP** 处理（版本 pin 不住、无来源包）。本单以 `node.exe` 替代第二语料，理由是**公开可下载 + 哈希可固定 + 结构更厚**；shell32 的 STOP 记录保留不改（DA210 §一/§二、`design/l2-slice-relocation-design.md` §2.2 原样）。

#### 2. ① 证据（run `50663181408`，success）

- artifact `a12-digest-pair` **3,429,490 B**，id `17380793743`。
- **形态是「读路径对」，不是「导入对」**：C7 已删 Java 内存实现，`nativeMem=false` 直接抛 `T1: compatibility mode removed`，故本轮不存在「Java 腿导入」。此前口径中「Java 腿导入」的写法**作废**。
- 19 表全 MATCH：`SUMMARY tables=19 match=19 empty=0 absent=0 diff=0 presence_diff=0 no_leg=0 rows_compared=173323 row_diffs=0`，`RESULT: PASS`；`dbdump --verify` **25 条 PASS / 0 FAIL**。
- **覆盖口径（必须照写）**：行腿覆盖 **9 张长键表**；**10 张索引表 `mode=off`，只有 digest 级证据**。因此**不得**表述为「19 表全部逐行等价」。
- 关键计数：`Relocations` **83,064**、`Symbols#0` **79,543**、`Comment History#0` **8,886**、`Function Data` **64,891**；7 张 `BigRefList` = 7,281 / 4,302 / 3,714 / 3,335 / 2,855 / 1,962 / 1,919（合计 **25,368**）。
- 库与内核：`.gbf` **170,672,128 B**，sha256 `f0003351108d4852628461428f13860f77146da4d39b86a2b4c1e2119f13b260`；内核 ABI `0x10006` **ACTIVE**。

#### 3. 缺口（如实记）

1. 10 张索引表无逐行腿，只到 digest 级。
2. 未跑 blender 备选。
3. 语料是 `-noanalysis` 口径，未做 analysis 口径对拍。

### 二、裁定

1. **第二语料＝`node.exe`**（Node.js v22.24.0 win-x64）。`A12` 状态：由「暂不排期」改为「**已以 `node.exe` 替代完成**」。
2. **`LS-8` 前置 ① 记已闭（`node.exe`）**；`LS-6`/`LS-7` 的 ⑤/① 引用同一语料。
3. **判据切换**：`M1` 现行判据用 `node.exe` 一组（**83,064 / 79,543 / 8,886 / 64,891**）；历史一组（13,234 / 11,484 / 4,399，DA218）**保留为历史**，不作现行判据。
4. **口径纠正**：本轮是读路径对；「Java 腿导入」不再是有效描述。
5. **不得外推**：「19 表全 MATCH」≠「19 表逐行等价」；索引表只到 digest 级。
6. 不改代码、ABI、`.gbf` 布局、开关默认；不改历史 DA 正文；不删 shell32 证据。

### 三、落点

1. 本条（`DA226`）。
2. `STAGE-INDEX.md`：`LS-8` 行 ① 记已闭（`node.exe`）；`LS-6`/`LS-7` 的 ⑤/① 引用同一语料；`A12` 状态行由「暂不排期」改为「已以 `node.exe` 替代完成」。
3. `design/l2-slice-relocation-design.md` §4.2：历史组保留为历史判据，新增 `node.exe` 组为 `M1` 现行判据。
4. `design/l2-slice-function-design.md`、`design/l2-slice-references-design.md`：语料 pin 与 ① 引用改指 `node.exe`。
5. `decision-log.md` 全局索引加行；「首个可用号」顺延 `DA227`。

### 四、残余

- 10 张索引表的逐行腿未做；若后续要求「索引行逐行等价」，须另跑逐行腿。
- blender 备选未跑。
- `-noanalysis` 之外的 analysis 口径未对拍。
- shell32 线 STOP 不变；其历史计数（13,234 / 11,484 / 4,399 与 `36,700` 行）保留，不再作为第二语料判据。

---

## DA227 `LS-8` `M1` 收口与期间关键更正：`Relocation` 读路径对（两语料）、根同步缺陷（#40）已修（2026-12-21）

**日期**：2026-12-21　**基线**：`828efdd9be1bf711de7ed23c2138a7303b8dc7bb`（`master`，启动时 `git ls-remote` 读到；PR #41 已并入，`693e0171` 为其前一提交）
**状态**：`LS-8` `M1` **已关账**（「`Relocation` 读路径对，两语料」）。本单 **docs-only**，不改代码/ABI/`.gbf` 布局/开关默认，不改历史 DA 正文。
**编号**：`DA227`。收号自检（2026-12-21，`828efdd9`）：`decision-log*.md` 内最大正式号为 `DA226`（2026-12-21 A12 换第二语料 + ① 证据落账单），`DA227` 未被占用；与 `decision-log.md` 索引「首个可用号」一致。

### 一、`M1-A`：只读取证工具三件（PR #39，merge `d51b610f`）

- 新增 3 个文件 **978 行**（#39 统计口径；#41 后 `RelocationReadTrace.java` 净 +3，三文件现值 981 行）：
  `RelocationReadTrace.java`、`run-ls8-reloc-pair.ps1`、`ls8_reloc_read_no_jvm.rs`。
- 文件落点：`Ghidra/Framework/DB/ghidra_scripts/RelocationReadTrace.java`、
  `docs/programdb/tools/run-ls8-reloc-pair.ps1`、`native/ghidra-native/tests/ls8_reloc_read_no_jvm.rs`。
- 范围判为 **A**：只读取证，**产品零接线**；读侧分类计数留 `M2`。本单不据此声称任何产品行为变化。

### 二、根同步缺陷：真实产品缺陷（已修，PR #40，merge `693e0171`）

- **现象**：`nativeL2IndexRow` 或 `nativeRelocationRowCodec` 关掉后 `-process` 崩溃，栈为 `Collections.sort(null)` 的 NPE。
- **根因**：C11/结构写丢弃内核 `gn_table_put` 返回的新表根；ABI 结果结构没有 root 字段，薄壳从不调
  `updateRootBufferIdFromNative` ⇒ 落盘出现「块表根新、子块表根旧」的坏根。
- **修法**：`gn_mem_add_block_res` **16 → 32 B**，尾部追加 `out_root[2]`；新增同义导出
  `gn_mem_struct_commit_roots`；壳侧 `adoptRootFromNative` 复用既有 `updateRootBufferIdFromNative`。
  `GN_ABI_VERSION` 仍 **`0x10006`**（append-only，不改既有签名与结构）。
- **验证**：`node.exe` 重导后三次重开（导入面 / 全开 / 只关两开关）逐字段相同：
  `blocks=8 subs=13 parentKeys=8 orphanBlocks=0 blocksRoot=5355 subsRoot=5356`，`ERROR|Exception` 计数均为 **0**。
- **必须记住**：**旧 DLL 写坏的 `.gbf` 坏根已落盘，改代码救不回来，只能重导。**

### 三、一处口径更正（保留过程，不抹掉）

- 期间曾判定「五个开关全是构造前提、无法构造两腿」。该结论被 #40 的修复**证伪**：NPE 是坏根造成，不是开关造成。
- 健康库上把 `nativeL2IndexRow` + `nativeRelocationRowCodec` 关掉可正常打开，**两腿成立**。
- 处理口径：试错过程保留；上段错误结论作废，仅作历史，不作判据。

### 四、`M1-B` 两腿结果（run `50697031791`，判据补充后）

| 项 | npp（v8.9.8.1） | `node.exe`（Node.js v22.24.0 win-x64） |
|---|---|---|
| trace 行数 | 46,320 | 290,666 |
| 排除 `TRACE-FNV` 后差异 | 0 | 0 |
| `Relocations#0` | `count=13234` `keyfnv=28b61b734d36fe2d` `bodyfnv=cbf29ce484222325` | `count=83064` `keyfnv=75a1baf87e22da9a` |
| `SIZE` | `n=13234 full=13234 setfull=13234 sethalf=6618 points=13224` | `n=83064 full=83064 setfull=83064 sethalf=41533 points=82995` |
| verify | 两次 `exit 0` | —（本条未列） |
| data-only FNV（两腿同） | `2c8fef0f01515150` | `27533773718cf345` |

- 两腿库与内核同源：npp `db` sha256 `f937365e…bc9497`、**20,250,624 B**；node `db` sha256 `994562a9…f20d59`、
  **170,672,128 B**；两腿 `dll` 同为 `5b9a6a27…e1da125`、`abi=0x10006`。
- 结论：两语料 trace 0 差异 + data-only FNV 两腿同 ⇒ `Relocation` 读路径**两腿等价**（trace 逐条相同），`M1` 关账判据成立。

### 五、工具补丁（PR #41，merge `828efdd9`）

- `RelocationReadTrace` 的 `traceFnv` 改为**排除 `LEG` 行**（+4/−1），trace 内容未动。
- 补前两腿 `TRACE-FNV` 必然不等（`LEG` 记录开关集，天然不同）；补后相等。`M1-B` 的「0 差异」按补后口径。

### 六、交付脚本三处缺陷（踩坑记录，单列）

1. `run-ls8-reloc-pair.ps1` 假设存在「五开关全 false 的 Java 腿」；C7（DA196）删掉 switch-on Java 回退后
   **该腿不存在**（`nativeMem=false` 直接抛 `T1: compatibility mode removed`）。
2. `Skip 1` 只跳过 `LEG`，**未跳过派生 `TRACE-FNV`**，原平台也永远不可能 PASS（两腿必然不等）。
3. 另有若干移植偏差，记在 `PORT-NOTES`（交付附带，本单不改脚本）。

### 七、裁定

1. **`LS-8` `M1` 关账**：判据口径为「`Relocation` 读路径对，两语料」（npp + `node.exe`）。
2. 根同步缺陷是**真实产品缺陷**，修复归 PR #40、记入本条台账；不归 `M1` 范围，且**旧坏库只能重导**。
3. 口径更正保留（第三节），错误结论作废但过程不抹掉。
4. 不翻任何开关默认（DA215 口径不变）；`M2`/`M3` 未开工。
5. 本单不改代码、ABI、`.gbf` 布局；不改历史 DA 正文。

### 八、落点

1. 本条（`DA227`）。
2. `STAGE-INDEX.md` 的 `LS-8` 行：`M1` 改「已关账（`Relocation` 读路径对，两语料）」。
3. `design/l2-slice-relocation-design.md`：新增 §4.1.1「`M1` 结果」（两语料数字、根同步修复引用 #40），同步片内状态行与 ① 状态。
4. `decision-log.md` 全局索引加行；「首个可用号」顺延 `DA228`。

### 九、残余

- 读侧分类计数留 `M2`；`M2` 写路径、`M3` 出口未开工。
- 交付脚本三处缺陷未修（第六节）。
- `node.exe` 的 `keyfnv=75a1baf87e22da9a` 以 trace 原文为准；未按 16 位补齐改写。
- 两语料均为 `-noanalysis` 口径；analysis 口径未对拍。

---

## DA228 `LS-8` `M2` 关账（范围 A：reloc 行写切换 + 计数器）与期间缺陷修复：schema 校验 #45、交付脚本三处 #46、既有失败登记（2026-12-21）

**日期**：2026-12-21　**基线**：`49782b915f7be179e4d795d43b4ced67c85b9404`（`master`；PR #45 merge `5cccbb8b`、PR #46 merge `49782b91` 均已并入）
**状态**：`LS-8` `M2` **已关账**（口径「范围 A：reloc 行写切换 + 计数器」）。本单 **docs-only**，不改代码/ABI/`.gbf` 布局/开关默认，不改历史 DA 正文。
**编号**：`DA228`。收号自检（2026-12-21，`49782b91`）：`decision-log*.md` 内最大正式号为 `DA227`（2026-12-21 `LS-8` `M1` 收口单），`DA228` 未被占用（全库仅 DA227 §八「首个可用号」的前向引用里出现 `DA228`，无正文条目）；与 `decision-log.md` 索引「首个可用号」一致。

### 一、`M2` 关账与范围 A 落地

- `M2`（reloc 行写切换 + 计数器）已合入 `master`，merge **`2d755dab`**。
- **范围 A 落地**：计数放在 `RelocationNativeRowSwitch`（`Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/reloc/RelocationNativeRowSwitch.java`）——`rowWrites` / `reads` / `nativeDecodes` / `javaDecodes` 四项。
- `maintenanceWrites` / `fallbackWarnings` 在 `wiring-counts.txt` 标注 **"deferred to M3"**，按裁定**不写 0**；`M2` 不加跨模块访问器（两者只在 `db.NativeIndexFieldIterator`/`db` 包内可达）。

### 二、schema 缺陷修复（PR #45，merge `5cccbb8b`，2 文件 +126/−1）

- **现象**：`DBRecord schema mismatch` 出现在 C2 首跑 `RelocationManager.add` → `NativeTableStorage.put:1436`（`Ghidra/Framework/DB/src/main/java/db/NativeTableStorage.java`）。
- **根因**：`Values` 列声明 `BinaryField`，adapter 传子类 `BinaryCodedField`；`Field.isSameType`（`Field.java:322`）用 `field.getClass() == getClass()` **精确类比**直接拒绝；Java 路径不做这项校验。
- **「导入成功、重开后写入才崩」的由来**：`hasSameSchema` 首行有实例同一性短路（`otherSchema == this.schema`，`DBRecord.java:141`）；同实例走短路，重开的记录才逐列比，于是缺陷只在重开后的写路径暴露。
- **修法**：`declared.getFieldType() == value.getFieldType() && declared.getClass().isAssignableFrom(value.getClass())`（`DBRecord.java:171-174`），**保留类型码相等**。
- 文件：`Ghidra/Framework/DB/src/main/java/db/DBRecord.java`（+24/−1）、`Ghidra/Framework/DB/src/test/java/db/NativeTableStorageTest.java`（+102/−0）。

### 三、C2 判据结果（run `50718186783`，两语料）

| 项 | npp（v8.9.8.1） | `node.exe`（v22.24.0 win-x64） |
|---|---:|---:|
| trace 行数 | 46,432 | 290,778 |
| 比较行 | 46,430 | 290,776 |
| 差异 | 0 | 0 |
| 索引行数 == 主表行数 | 13,279 | 83,109 |
| db 体积 | 20,250,624 B | 170,672,128 B |

- `fallbackWarnings=0`（写读两趟、两腿全 0）。
- 4 个 oracle（每腿 main + index）`dbdump --verify` 全部 `RESULT: PASS` 且 `exit 0`。
- 两腿 fnv/sha256 **不同**（leg 各自落盘）；digest 比较排除 `LEG` 与派生 `TRACE-FNV` 后**逐字节相等**。
- run `50718186783`（`scratch: LS-8 M2 C2 evidence run on master 5cccbb8b`，head `c8fee0ef`）command 级 success；artifact `ls8-m2-pair` **17,615,657 B**。

### 四、交付脚本三处缺陷修复（PR #46，merge `49782b91`，2 文件 +18/−8）

- 文件：`Ghidra/Framework/DB/ghidra_scripts/RelocationWritePayload.java`（+3/−3）、`docs/programdb/tools/ls8-m2/run-ls8-reloc-write-pair.sh`（+15/−5）。
1. `GhidraScript.startTransaction` 不存在 → 改 `currentProgram.startTransaction` / `currentProgram.endTransaction`（共 **3 处调用**）。
2. headless 日志行尾带 ` (GhidraScript)` 后缀未剥离 → digest 抽取加 `sed -E 's/[[:space:]]+\([A-Za-z]+\)$//'`。
3. 两腿 payload 比较含必然不同的首行 `LEG` → 改为 `tail -n +2` 后比较。
- 三处修复均在 `master` 上确认存在（`49782b91`）。

### 五、既有失败登记（非本轮引入）

- `testStalePageMidPageContinuesAtNeighbour` 在 `test-table-engine` 扁平内存引擎 + `-I docs/programdb/tools/native-table.init.gradle` 下**必失败**：`java.lang.IllegalArgumentException: gn_table_bind_master: the in-memory engine has no master table to bind`；栈 `NativeTableStorage.check:1839` → `bindMaster:1067` → `Table.selectNativeStorage:176` → `Table.<init>:136` → `DBHandle.createTable:1222/1203`。
- 基线 `2d755dab`（run `50725814891`）同样失败：`{'tests': 21, 'failures': 1, 'errors': 0, 'skipped': 0}`；`master` 加入 schema 修复后 `23/1/0/0`，多出的两例是新增用例且**均通过**。
- 结论：**需要 full 引擎或 `native-table-real.init.gradle` 才可跑**；扁平内存引擎下该用例无解。
- **附带坑**：DB 的 `Test` 任务配了 `ignoreFailures`，`dbtest_exit` **恒为 0**，判据只能看 totals。

### 六、门禁读数（合 #46 后）

- 薄壳门禁：`declarations=321 exports=321`；`SUMMARY total=906 exempted=1 roleMarked=48 unexempted=857 r8PublicOracle=0 unclassified=0 files=36 registerEntries=4 staleEntries=3 staleRoleMarkers=0`。
- Ratchet：`new=0 grown=0 stale=0 unexempted=857 baseline=555`。
- `mem-regression`：`{'tests': 151, 'failures': 0, 'errors': 0, 'skipped': 0}`，22 类。
- CI 期间 `build (ubuntu-latest)` 两次因 Maven Central **429**（`commons-io:commons-io:2.21.0`）失败，属基础设施；空提交重触发后通过。

### 七、裁定

1. **`LS-8` `M2` 关账**，口径「范围 A：reloc 行写切换 + 计数器」；`maintenanceWrites`/`fallbackWarnings` 记 `deferred to M3`，**不写 0**、不补访问器。
2. schema 校验（#45）是**真实缺陷修复**，修法保留「类型码相等 + 子类可赋值」；不改 ABI/`.gbf` 布局。
3. 交付脚本三处缺陷（#46）属**工具面**，不改产品行为；三处修复均在 `master` 上确认存在。
4. `testStalePageMidPageContinuesAtNeighbour` 登记为**既有失败**（基线 `2d755dab` 即失败），不归本轮；`dbtest_exit` 不作判据，只看 totals。
5. 第三节 `fallbackWarnings=0`（run 实测）与第一节「`deferred to M3`」（`wiring-counts` 口径）**分属不同出处**，本单不换算、不合并口径。
6. 门禁读数照抄实测绝对数，不推算减量。
7. 本单不改代码、ABI、`.gbf` 布局、开关默认；不改历史 DA 正文。
8. **订正（2026-12-21，`LS-8` `M3` 开工时发现）**：第一节与裁定 1 的括注原文「两者只在 `db.NativeIndexFieldIterator`/`db` 包内可达」与 `master` 代码不符——`maintenanceWrites()`（`NativeIndexFieldIterator.java:145-147`）与 `fallbackWarnings()`（`:157-159`）均为 `public static`，`RelocationDBAdapterV6` 已 `import db.*` 并在用 `NativeIndexFieldIterator.isEnabled()`（`:123`）。原表述保留不改；实际状态为「访问器可达，缺的是按域归因」。`M3` 按全局口径直接读这两个访问器（片设计 §4.2.1），不改 `db` 层、不新增 API。

### 八、落点

1. 本条（`DA228`）。
2. `STAGE-INDEX.md` 的 `LS-8` 行：`M2` 改「已关账（范围 A：reloc 行写切换 + 计数器）」。
3. `design/l2-slice-relocation-design.md`：`M2` 行状态改「已关账」；新增 §4.1.2「`M2` 结果」（两语料判据数字、#45/#46 引用）；同步片内状态行与「当前卡点」。
4. `decision-log.md` 全局索引加行；「首个可用号」顺延 `DA229`。

### 九、残余

- `maintenanceWrites`/`fallbackWarnings` 计数留 `M3`；`M3` 出口未开工。
- `testStalePageMidPageContinuesAtNeighbour` 仍需 full 引擎或 `native-table-real.init.gradle`；`ignoreFailures` 掩盖退出码的问题未修。
- 门禁 `unexempted=857` 本轮未动；`staleEntries=3` 读数照记，处置沿用 DA224 未决项。

---

## DA229 `LS-8` `M3` 关账（出口取证：两语料 digest 差分对 + 全库掩码行比对 + 两计数断言）与四项门禁、DB/SM 非退化复跑（2026-12-21）

**日期**：2026-12-21　**基线**：`6993cdcecec6ec3ab363b14d0c55ad4fe90cbed0`（`master`；PR #48 merge）
**状态**：`LS-8` `M3` **已关账**；`LS-8` 全片 `M0`–`M3` 全部关账。本单 **docs-only**，不改代码/ABI/`.gbf` 布局/开关默认，不改历史 DA 正文。
**编号**：`DA229`。收号自检（2026-12-21，`6993cdce`）：`decision-log*.md` 内最大正式号为 `DA228`（2026-12-21 `LS-8` `M2` 关账单），`DA229` 未被占用（全库仅 DA228 §八「首个可用号」与 `decision-log.md`「未发号条目」的前向引用里出现 `DA229`，无正文条目）；与 `decision-log.md` 索引「首个可用号」一致。

### 一、`M3` 入库（PR #48，`ls8/m3`，5 文件 +602/−4：3 改 2 新）

| 文件 | 增/删 | 性质 |
|---|---:|---|
| `docs/programdb/tools/ls8-m3/run-ls8-reloc-m3-pair.sh` | +373/−0 | 新增：出口 runner（digest 差分对 + 4 次 `dbdump --verify` + 全库掩码比对 + 两计数断言） |
| `docs/programdb/tools/ls8-m3/full_db_mask_compare.py` | +205/−0 | 新增：全库掩码行比对 |
| `docs/programdb/design/l2-slice-relocation-design.md` | +22/−3 | 新增 §4.2.1「`M3` 两个计数的口径」 |
| `docs/programdb/decision-log-da153-slices.md` | +1/−0 | DA228 §七第 8 条订正 |
| `docs/programdb/STAGE-INDEX.md` | +1/−1 | `LS-8` 行状态 |

- 改动全部是 **docs + tools**：**产品 Java/Rust 0 改动**；`db` 层、ABI、开关默认、`M1`/`M2` 四项计数语义、`M2` runner 及其正则均未动。
- 首轮四项门禁全绿、无 Maven 429：`base-tests` 4m50s、`build` 9m27s、`mem-regression` 4m39s、`thin-shell-gate` 2m39s。
- merge **`6993cdce`**，本单基线即此提交。

### 二、出口取证（run `50734276216`，success，head `351436e8`；两个 job `pair` + `nondegradation`）

证据**只在 artifact** `ls8-m3-pair` / `ls8-m3-nondegradation`，**未入仓**。

| 项 | node（`node.exe` v22.24.0 win-x64） | npp（v8.9.8.1） |
|---|---|---|
| pair 退出码 | `pair_exit_node=0` | `pair_exit_npp=0` |
| main / index digest | MATCH / MATCH | MATCH / MATCH |
| `dbdump --verify` | 4 次全 PASS（`Relocations` / `Relocations#0` 各 `count=83109` ×2 腿，exit 0） | 4 次全 PASS（各 `count=13279` ×2 腿，exit 0） |
| 全库掩码比对 | `RESULT: MASKED-IDENTICAL tables=114 compared=85 unsupported=0 diffRows=0 maskedRows=0 unmaskedRows=0 lenDiff=0 presenceDiff=0 rowCountDiff=0` | `RESULT: MASKED-IDENTICAL tables=100 compared=71 unsupported=0 diffRows=0 maskedRows=0 unmaskedRows=0 lenDiff=0 presenceDiff=0 rowCountDiff=0` |
| native 写腿计数 | `maintenanceWrites=171 >= rowWrites=45` | 同 |
| Java 写腿计数 | `maintenanceWrites=0 rowWrites=0 verdict=N/A` | 同 |
| `fallbackWarnings`（写/读 × 两腿 4 条） | 全 0 | 全 0 |

- 整库指纹（**不作判据**，DA218）：node 两腿 170,672,128 B（fnv `2297545e517eb0ea` / `ed69c0fd7582a825`）；npp 20,250,624 B（`41b3a3713430a070` / `6b07120b5383597c`）。两腿 sha256 不同（各腿各自落盘，见 artifact `store-manifest.json`）。
- 行数：83,109 / 13,279 = 语料基线 83,064 / 13,234 + 构造负载 45。
- 计数证据沿用 `M2` 的既有 `DB-COUNTERS` 行（`servedRows`/`pointQueries`/`maintenanceWrites`/`unsupportedIterators`/`fallbackWarnings`），`M3` 不新增计数面。

### 三、四项门禁（合 #48 后）

- 薄壳门禁：`declarations=321 exports=321`；`SUMMARY total=906 exempted=1 roleMarked=48 unexempted=857 r8PublicOracle=0 unclassified=0 files=36 registerEntries=4 staleEntries=3 staleRoleMarkers=0`。
- Ratchet：`RATCHET new=0 grown=0 stale=0 unexempted=857 baseline=555`。
- `mem-regression`：`{'tests': 151, 'failures': 0, 'errors': 0, 'skipped': 0}`，22 类。

### 四、DB/SM 非退化（native 口径，同 run 的 `nondegradation` job）

口径：`native-mem.init.gradle` + `native-table-module.init.gradle`。

| 套件 | 本轮读数 | 锚点（DA220，`d0665be6`） |
|---|---|---|
| `db-native` | **643 / 0 / 0 / 30**（53 类，exit 0） | 641 / 0 / 0 / 30 |
| `sm-native` | **1205 / 0 / 0 / 4**（136 类，exit 0） | 1196 / 0 / 0 / 3 |

- DB 的 +2 正是 schema 修复（#45）新增的两例（DA228 §二）。
- SM 的 +1 skip 是 `SignatureClusterProductWiringDiffTest#productWiringLegsAndNoJvmReadAgree`：该 job 不构建 `dbdump`，`Assume` 跳过（artifact XML 原文 `dbdump was not built, so the JVM-free read is not verified in this run`）。
- **SM 的 +9 例总数差已逐类对上**（依据：`compare d0665be6...6993cdce` 内 `SoftwareModeling/src/test` 只新增 2 个文件、修改 1 个；例数取同 run artifact 内 `build/test-results/test/TEST-*.xml` 的 `tests=` 属性）：
  - `RelocationNativeRowWiringTest` **+4**（`8ff7d97c`，`M2`）；
  - `FunctionNativeRowSwitchTest` **+4**（`ed830d60`，LS-6 开关骨架）；
  - `RelocationNativeRowSwitchTest` **7 → 8**（`8ff7d97c`，`M2` 增加 `testCounterSurfaceCoversOnlyAdapterVisibleQuantities`）。
  - 4 + 4 + 1 = 9，与总数差一致；0 failures / 0 errors。

### 五、裁定

1. **`LS-8` `M3` 关账**；`LS-8` 全片 `M0`–`M3` 关账（`M0` DA216、`M1` DA227、`M2` DA228、`M3` 本条）。
2. **全局口径、不按域归因**（片设计 §4.2.1 第 1 条）：两计数仍为 `db.NativeIndexFieldIterator` 的全局静态量；按域归因是实现层额外收益，不属 `M3` 出口，记残余。
3. `maintenanceWrites >= rowWrites` **只在 native 腿生效**；Java 腿记 `N/A`，**不用 0 冒充通过**。
4. `fallbackWarnings` 保持全局、**6 个落点全计**，断言全程 `== 0`（本轮 4 条读数全 0）。
5. **机制不动**：不改 `db` 层、不新增 public API、ABI 不动；证据走既有 `DB-COUNTERS` 行；`WIRING-COUNTS` 与 `RelocationNativeRowSwitchTest` 的「不含这两项」断言保持原样。
6. 整库指纹只作同次运行配对标识，**不作判据**（DA218）。
7. 本单不改代码、ABI、`.gbf` 布局、开关默认；不改历史 DA 正文。

### 六、落点

1. 本条（`DA229`）。
2. `design/l2-slice-relocation-design.md`：§4.1 `M3` 行状态改「已关账」；新增 §4.2.2「`M3` 结果」；同步文首状态行与「当前卡点」。
3. `STAGE-INDEX.md` 的 `LS-8` 行：`M3` 改「已关账」，并写明全片 `M0`–`M3` 已关账。
4. `decision-log.md` 全局索引加行；收号自检改「最大正式号 `DA229`、首个可用 `DA230`」。

### 七、残余

- **按域归因未做**（全局口径的既定取舍，§4.2.1 第 1 条）。
- **掩码只套 DA186 Q4=a 的 7 组**，未扩。
- **证据只在 artifact**（`ls8-m3-pair` / `ls8-m3-nondegradation`），未入仓。
- `testStalePageMidPageContinuesAtNeighbour` 的既有失败与 `dbtest_exit` 恒 0 的问题（DA228 §五）未修。

---

## `DA-待定-ls6`：`LS-6` 立项与 `M1` 准入订正（首个可用 `DA230`）

- **日期**：2026-12-21
- **状态**：已生效（docs-only + `M1-A` 工具，产品零接线；基线 `e3d98c2b`）
- **编号**：`DA-待定-ls6`（分支内编号；master 合入时按 `STAGE-INDEX.md` §6.1 规则发号）
- **依据**：DA148、DA213 §7.1.3、DA214/DA215、DA219（`M0`）、DA221、DA222（npp 腿）、DA226（`node.exe`）；owner 2026-12-21 裁定

### 一、裁定

1. **`LS-6` 立项**：分支 `l2/function` 登记（`STAGE-INDEX.md` §6.1）；`M0` 保持已关账（DA219），不重开。
2. **① 不折算**：`A12` 的 `node.exe` 19 表对拍**不得**作为 `LS-6` ① 的第二语料腿。依据：该轮 10 张索引表
   `mode=off` 只有 digest 级；本片判据落在 `Thunk Functions` 这类**索引入口**上；**索引表无行腿证据，
   digest 级不等价于逐键等价**。⇒ **必须本片立目复跑**（`run-ls6-function-pair`：主表 `TableDigest.java` +
   索引 `TableRawDigest.java -StoredKeys` + 同库两腿 `dbdump --verify`）；**不保留「能否折算」的口子**，
   后续折算提案须另立单重裁。复跑前 ① 未闭、`M1` 不得关账。
3. **⑤ 构造负载口径**：`Thunk Functions` 0 行按 **EMPTY**（只证空表形状 `ver=0`/`root=-1`/`rows=0`），
   **不作行等价**；`Function Tags` / `Function Tag Map` 两语料 **absent** 只证「不存在」，行等价必须由
   **构造负载**背（`DBHandle.saveAs` 落盘 → 双腿 `TableDigest`/`TableRawDigest -StoredKeys` → `dbdump --verify`）；
   ⑤ 闭条件＝「两语料立目 digest 对」+「标签两表构造负载腿」，缺一不闭。
4. **契约 §10.7 定稿**：去掉「草案…`M1` 开工前定稿」的悬挂表述，补「索引表须逐键行腿」「`A12` 不折算」。
5. **`M1` 只放行工具层（`M1-A`）**：落在 `docs/programdb/tools/ls6-m1/`，产品零接线、不跑语料、不出证据、
   不关账；`M1` 取证由 CI 另派会话。

### 二、落点

1. 本条（`DA-待定-ls6`）。
2. `design/l2-slice-function-design.md`：文首状态、§2.1 ①④⑤、§2.2 裁定与构造负载段、§2.3 里程碑表、
   §3.8 骨架现状（登记 `forSchema` 未落）、§4.1 `M0`/`M1-A`/`M1`、§5.4、§6.4。
3. `rust-core-boundary-contract.md` §10.7：定稿 banner、证据口径 1/2、停车条件 6、回退段。
4. `STAGE-INDEX.md`：§2 `LS-6` 行、§4 第 5 行、§4.1 `LS-6` 行、§6.1 新行。
5. `decision-log.md`：全局索引加行；未发号条目 5→6 条。
6. `docs/programdb/tools/ls6-m1/`：`run-ls6-function-pair.sh`、`FunctionReadTrace.java`、`README.md`（`M1-A`）。

### 三、发现的规格/实现差额（只登记，不补）

- `M0` 交付的 `FunctionNativeRowSwitch` 只有 `isEnabled()`；设计 §3.8 的 `forSchema(Schema)` **未落**。
  属 M0 差额，本单不补实现；`M2` 若需要，按片设计 §5.2 另立单。
- `Thunk Functions` 0 行在 npp 只是空表形状（DA222 `EMPTY`），第二语料未按本片立目取证。

### 四、未验证

- 两语料立目 digest 对未跑（待 CI 另派会话）；`M1-A` 只做 `bash -n` / `py_compile` 静态校验。
- 未跑 Java 编译、未跑 Ghidra/Gradle、未跑 CI，未产出任何 `M1` 证据。

---

## DA230 `LS-6` `M1` 关账（Function 域只读取证：两语料两腿逐行相等、六入口 oracle、⑤ 构造负载）与计数口径、三处偏差、工具契约缺陷（2026-12-22）

**日期**：2026-12-22　**基线**：`cbda4fe87773aceaac477eae8ee686f16a36f94d`（`master`；`M1` 期间入库 PR #50–#63）
**状态**：`LS-6` `M1` **已关账**（`M0` 保持已关账）；判据 ① ⑤ **已闭**、②③④⑥ 不变。本单 **docs-only**，不改代码/ABI/`.gbf` 布局/开关默认，**不动 `LS-8` 已关账内容**，不改历史 DA 正文。
**编号**：`DA230`。收号自检（2026-12-22，`cbda4fe8`）：`decision-log*.md` 内最大正式号为 `DA229`（2026-12-21 `LS-8` `M3` 关账单），`DA230` 未被占用（全库仅 `DA-待定-ls6` 标题与 DA229 §六「首个可用号」的前向引用里出现 `DA230`，无正文条目）；与 `decision-log.md` 索引「首个可用号」一致。

### 一、裁定（先钉口径）

1. **`fallbackWarnings` 按「native 腿归因、java 腿结构性 0」记。** `NativeIndexFieldIterator` 只在 native L2 index row 开关打开时才构造；
   java 腿那一路没有 native 迭代器，`servedRows` / `pointQueries` / `maintenanceWrites` 三个计数在本进程里必然为 0。
   没有 native 迭代就无所谓 native fallback，**`fallbackWarnings` 的那个 0 是空真值，既不作为证据、也不算失败**。
2. **判据由 native 腿承担**（两语料实测，原文）：
   - npp：`servedRows=10843 pointQueries=18 maintenanceWrites=126 fallbackWarnings=0`
   - node：`servedRows=79120 pointQueries=18 maintenanceWrites=126 fallbackWarnings=0`
   - 两语料 native 腿 `unsupportedIterators=1` —— **明确拒绝并记账，不并入 `fallbackWarnings`**。
3. **`M1` 关账判据**＝两语料两腿逐行相等 + 六入口 oracle + 4 份 `dbdump --verify` exit 0 + ⑤ 构造负载两腿全 MATCH；
   ① ⑤ 据此闭，②③④⑥ 状态不变（④ 已于 2026-12-21 由契约 §10.7 定稿闭）。
4. **K1 满足**：`Function Data` / `Thunk Functions` 的键全落在符号 id 空间且等于函数自身符号 id，非稠密 `1..N`。
5. 本单不改代码、ABI、`.gbf` 布局、开关默认；`M2` 未开工；历史 DA（含 `LS-8` 全片关账）一律不改。

### 二、`M1` 入库（PR #50–#63，14 个）

- 入口/放行：#50（准入文档：① 不折算、⑤ 构造负载口径、契约 §10.7 定稿、`M1-A` 放行）、#51（`M1-A` 只读取证工具，产品零接线）。
- 取证工具三件：#54（⑤ 标签两表 + thunk 索引构造负载）、#58（三条附加不变量探针）、#63（计数采样移入读 trace 趟）。
- 其余 #52/#53/#55/#56/#57/#59–#62 为上述工具的契约/匹配修正（根因见 §七，不逐条记实现细节）。
- 全部落在 `docs/programdb/tools/ls6-m1/` 与 docs：`run-ls6-function-pair.sh`、`FunctionReadTrace.java`、`FunctionPayload.java`、`run-ls6-function-payload.sh`、`FunctionInvariantProbe.java`、`run-ls6-function-invariants.sh`、`README.md`。**产品 Java/Rust 0 改动**。

### 三、两腿逐行相等与 oracle / verify

| 项 | npp | node（`node.exe`） |
|---|---|---|
| trace 行数（两腿） | 33,414 / 33,414 | 259,574 / 259,574 |
| 比较行（两腿） | 33,412 / 33,412 | 259,572 / 259,572 |
| 判定 | `MATCH` | `MATCH` |
| `TRACE-FNV` 逐行重算（`no_derived` / `data_only`） | 两语料一致 | 两语料一致 |
| oracle | `MATCH digests=1` | `MATCH digests=1` |
| `dbdump --verify` | 4 份全 `exit: 0` | 同 |

### 四、六入口（片设计 §3.3）与 ⑤ 构造负载

- 六入口两语料两腿全 `RESULT: PASS`（**⑤ 负载后**取值）：npp `count=8351 full=8351 points=8351 thunks=8351 tags=8351 tagtable=2`；
  node `count=64891 … tagtable=2`。
- **⑤ 构造负载（run `50807690074`）**：负载后 `Function Tags` **2**、`Function Tag Map` **3**、`Function Tag Map#0` **3**、
  `Thunk Functions#0` **1**；tag-digest / index-digest / payload-manifest / read-trace **四项两腿全 `MATCH`**；
  每腿 3 次 `dbdump --verify` 全 `exit: 0`；构造数据带 `LS6M1-CONSTRUCTED` 标记（不混入语料统计）。
- **索引兄弟 == 主表**：负载前 `Thunk Functions` **0** / `#0` **0**（两语料两腿同）；`Function Tags` / `Function Tag Map`
  与 `Function Tag Map#0` 为 **ABSENT**（**不折算成 0**）；负载后 **1/1**、**3/3**。

### 五、K1 与计数采样

- **K1**：`Function Data` **8,351 / 64,891** 行、`Thunk Functions` **1** 行（负载后），`hits=0`；键全落在符号 id 空间且等于函数自身符号 id，非稠密 `1..N`。
- **计数采样（run `50836325135`）**：四格原文与 §一 读数一致；采样点在 `FunctionReadTrace` 收尾，`println` 只进日志、不进 trace。

### 六、三处偏差（照实记）

1. 设计写 `DBHandle.saveAs`，实际用「每腿独立工程副本 + 可写趟末落盘」——`-process` 级读腿打不开独立 `.gbf`；
   判据意图（各腿从**已落盘**数据读回）未变。
2. 索引腿走 `TableRawDigest storedkeys` + `dbdump --verify`，与 `LS-8` 同法。
3. §3.3 第 2 行 `adapter.iterateFunctionRecords()` 在产品**无调用点**且 adapter 包私有；trace 走公开入口
   `FunctionManager.getFunctions(true)`，`table.iterator()` 缝隙由 `TableDigest` 覆盖。

### 七、工具契约缺陷（只记根因，不记已修实现）

换项目仍会踩的契约类根因六条：① headless 日志前缀导致**行首锚定 grep 失配**；② `getThunkFunctionIds` 契约**允许 `null`**
而探针未接；③ 脚本内 `save` 与 headless **事务锁冲突**；④ oracle 头字段**不能带空格**；⑤ `LEG` 行须**排除**；
⑥ `ABSENT` 行须先**剥前后缀**再匹配。

### 八、落点

1. 本条（`DA230`）。
2. `design/l2-slice-function-design.md`：文首状态、§2.1 ①⑤、§4.1 `M1` 行改「已关账」；新增 §4.1.1「`M1` 结果」表。
3. `STAGE-INDEX.md`：§2 `LS-6` 行、§4 第 5 行、§4.1 `LS-6` 行改「`M0`/`M1` 已关账」。
4. `decision-log.md`：全局索引加行；收号自检改「最大正式号 `DA230`、首个可用 `DA231`」。

### 九、残余

- `M2`（写路径，行级）未开工；`M3` 出口未开工。
- 工具契约缺陷只登记根因，**未另立单修**；`adapter.iterateFunctionRecords()` 本身未逐字覆盖（偏差 3）。
- 证据只在 artifact `ls6-m1-pair` / `ls6-m1-payload`，未入仓。

---

## `DA-待定-ls7-m1`：`LS-7` 立项与 `M1` 准入（五条 owner 裁定；`M1` 只读取证工具落地）（2026-12-22）

**日期**：2026-12-22　**基线**：`10c138d6638c2fd58c7b937e598b3a43619115f2`（`master`）
**状态**：`LS-7` **已立项**（片号沿用 `DA-待定-ls7`，正式号待 `M1` 关账时发，照 `LS-6` → `DA230` 的做法）；`M1` **进行中**。
**编号**：`DA-待定-ls7-m1`（分支/未推送单，按 `STAGE-INDEX.md` §6.1 规则 1 使用待定号）。收号自检（2026-12-22，`10c138d6`）：
`decision-log*.md` 内最大正式号为 `DA230`（2026-12-22 `LS-6` `M1` 关账单），首个可用 `DA231`。

### 一、owner 五条裁定（2026-12-22）

1. **立项**：`LS-7` 立项，片号先留 `DA-待定-ls7`，`M1` 关账时再发正式号；`STAGE-INDEX` 改「已立项、`M1` 进行中」，不写「候选」。
2. **①⑤ 的闭法**：**不走「npp 预演」**，直接两语料立目复跑；以 `M1` 首轮两语料两腿的逐表 digest 对 +
   `BigRefList_*#0` 键摘要为 ①⑤ 的闭证，`M1` 本身就是那组差分证据，不另设前置轮。
   首轮若两腿不等，立即停、报差异，不进入任何接线类工作。`BigRefList_*` 张数按 `dbdump --list` 实枚举
   （npp 1 / node 7 只是预期），实测几记几，不得写死、不得按另一语料推。
3. **④ 定稿**：契约 §10.8 去「草案……`M1` 开工前定稿」，改「定稿（2026-12-22）」，内容不动。
4. **§4.2 转正**：标题与前言去掉「草案，不作开工授权」，改为 `M1` 出口判据；六条正文不动，
   前言补「六条自 2026-12-22 起为出口判据」。
5. **两个口径缺口**：
   - **五个读入口** = R2 `Table.getRecord(long)`、R3 `AddressKeyIterator`、
     R4 `Table.findRecords`→`NativeIndexFieldIterator`、R5 `Table.iterator()`、R6 `DBHandle.getTable(name)`；
     R1 `DbCache` 是实现细节、R7 `dbdump` 是 oracle 工具，均不算入口；某入口对 references 不可达时记
     `ABSENT` 并说明原因，不硬凑五项、不拿别的入口顶。
   - **交付物取并集**：§4.1 的 `read-trace.txt`/`rawkey-oracle.txt` 与 §4.3 的 `verify.txt`/`report.md`/
     `store-manifest.json`/`source-hashes.json`/`*.log.cmd` 全交，不二选一（另加 `invariants.txt`）。

### 二、口径落字

- `STAGE-INDEX.md`：§2 `LS-7` 行、§4 第 6 行、§4.1 `LS-7` 行——候选 → 已立项、`M1` 进行中；
  ①⑤ 改「由 `M1` 首轮承担（进行中，不设前置轮）」；④ 改「已闭（§10.8 于 2026-12-22 定稿）」。
- 片设计 `design/l2-slice-references-design.md`：文首状态、§2.1 ①④⑤ 与结论行、§2.5 排序依赖、§4.1 `M1` 行
  （五入口枚举 + 交付物并集 + 状态）、§4.2 标题与前言的转正、§4.3 每腿必交（并集）、§5.5 回填。
- 契约 §10.8：草案 → **定稿（2026-12-22）**；正文未改，仅状态行同步为「已立项、`M1` 进行中」。
- 本单**不改产品代码、不改 ABI（`GN_ABI_VERSION` 仍 `0x0001_0006`）、不改 `.gbf` 布局、
  不改任何开关默认、不落开关骨架**。

### 三、`M1` 工具（产品零接线）

`docs/programdb/tools/ls7-m1/` 四件：`ReferencesReadTrace.java`（五入口返回序列，`LEG`/`TRACE-FNV` 口径同 `LS-6`）、
`ReferencesInvariantProbe.java`（判据 4 哨兵形态计数、K1/K2、`fallbackWarnings`）、`run-ls7-references-pair.sh`
（两腿：trace → 形态计数 → 主表 digest → `#0` storedkeys → `dbdump --verify` → 三路比对，并出
`store-manifest.json`/`source-hashes.json`/`*.log.cmd`）、`README.md`。表名一律由 `dbdump --list` 实枚举，
两种动态表前缀各写一张常量。

**如实登记的两处偏差**：① `ghidra.db.nativeReferenceRowCodec.enabled` **尚无产品开关**（片设计 §6 只有建议），
故两腿只差索引读路径；主表行等价由 `TableDigest`（Java `Table` API）对 `dbdump`（Rust 原生读）的 `--verify` 承担，
`LEG` 行记 `requested`，**不据此宣称「两套实现逐行等价」**。② `COUNTERS`/`RESULT` **不参与**两腿比对
（DA230 同口径：Java 腿在 native-only 计数上结构性为 0）。

### 四、落点

1. 本条（`DA-待定-ls7-m1`）。
2. `STAGE-INDEX.md`、片设计、契约 §10.8 按 §二。
3. 新增 `docs/programdb/tools/ls7-m1/` 四文件（3 工具 + `README.md`）。
4. `decision-log.md`：全局索引加行；「未发号条目」6 条 → 7 条。

### 五、未做 / 残余

- `M1` 两语料两腿**未跑**：本环境无 JDK/Gradle/`dbdump`/语料，只交工具与文档；静态校验为
  `bash -n`、内嵌 Python `py_compile`、Java 括号平衡与 API 签名核对。
- `M1` 出口判据第 6 条（非退化基线）**不在脚本内**，由 CI 按片设计 §7.2 另跑。
- `M2`/`M3` 未开工；开关骨架未落（片设计 §6 仍是建议）。

> **状态追记（2026-12-22，DA231）**：本条目待发号状态由 `DA231` 承接；`LS-7` `M1` 已于 2026-12-22 关账（`DA231`）。原「`M1` 进行中 / 两语料两腿未跑」表述作历史保留。

---

## DA231 `LS-7` `M1` 关账（References 域只读取证：两语料两腿 oracle/verify 一致、动态表实枚举、三处偏差、工具契约缺陷）（2026-12-22）

**日期**：2026-12-22　**基线**：`795e89fc1d9514a203abf3fa2c5a569284f0e6d2`（`master`；`M1` 期间入库 PR #65、#66）
**状态**：`LS-7` `M1` **已关账**（`M0` 保持已关账）；判据 ① ⑤ **已闭**、②③④⑥ 不变。本单 **docs-only**，不改代码/ABI/`.gbf` 布局/开关默认，**不动 `LS-6`/`LS-8` 已关账正文**，不改历史 DA 正文（本单指定替代的待发号状态以追记标注）。
**编号**：`DA231`。收号自检（2026-12-22，`795e89fc`）：`decision-log*.md` 内最大正式号为 `DA230`（2026-12-22 `LS-6` `M1` 关账单），`DA231` 未被占用（仅 `DA-待定-ls7` / `DA-待定-ls7-m1` 的待发号表述与前向引用里出现 `DA231`，无正文条目）；与 `decision-log.md` 索引「首个可用号」一致。

### 一、裁定（先钉口径）

1. **`M1` 关账判据**＝片设计 §4.2 六条全部实测 PASS：两语料两腿 oracle/verify 一致 + 五个读入口 trace 逐行相等 + 哨兵形态计数两腿相同 + 四层 digest 一致 + 非退化失败集 `new=0 gone=0`。全程未放宽判据、未改判据去凑结果；一次不中即停（首跑日志归一化缺陷见 §二，修后重跑）。
2. **开关面如实标注**：`ghidra.db.nativeReferenceRowCodec.enabled` **目前没有产品开关**（片设计 §6 只有建议、未落代码），两腿都传该 `-D` 也不起作用（`LEG` 行仅记 `requested`）；两腿真实差异面＝**索引读路径**（`nativeL2IndexRow` java=false / native=true）与**读入口序列**；主表行等价由 `TableDigest`（Java `Table` API）对 `dbdump --verify`（Rust 原生读）承担。**不写成「两套实现逐行等价」**，不为凑「两腿不同」改开关或判据。
3. **`fallbackWarnings=0` 的记账**：native 腿读后 `servedRows=0`，按规则（`servedRows>0` 才算数）本轮只**如实记录原始值、不记作已验证证据**；不因此改工具或判据。原因：R4 `Table.findRecords` 走点查（计入 `pointQueries`），`#0` 的 `table.indexIterator(col)` 走 `keyIterator()`（Java 路径），本轮读入口未驱动 `NativeIndexFieldIterator` 流式迭代。
4. **K1/K2 与哨兵**：主表/动态表键原值往返，`K1 ... unmapped=0 roundtripMismatch=0`；动态表 `K2 dense=1 gaps=0`；`Ref Data` NULL 哨兵形态由两腿相同形态计数判，单看行数不作判据。

### 二、`M1` 入库（PR #65、#66）

- **PR #65**（合并 `5295313e8983d694e59e4331bf480c03525ac68a`）：LS-7 M1 只读取证工具 4 文件（`ReferencesReadTrace.java` / `ReferencesInvariantProbe.java` / `run-ls7-references-pair.sh` / `README.md`）+ 5 份文档（五条 owner 裁定落账、契约 §10.8 转正、片设计 §4.2 转正等）；9 文件 +1,596/−27，产品 Java/Rust **0 改动**；四项 CI（`thin-shell-gate` / `mem-regression` / `Build Ghidra` / `base-tests`）全绿，`--merge`。
- **PR #66**（合并 `795e89fc1d9514a203abf3fa2c5a569284f0e6d2`）：修 `script_lines()` **剥离顺序**——原实现先剥 ` (GhidraScript)` 后缀再删尾随空格；headless 日志后缀后还有尾随空格，后缀未剥掉，导致 oracle 行带上 ` (GhidraScript)`，首跑 npp java 腿 `dbdump --verify` 以原文 `dbdump: oracle line 2 has a field without '=': (GhidraScript)` 停下。修复只调换两处 `sed` 次序（先删尾随空格，再剥前缀/后缀），不改判据/开关/探针/oracle 格式/digest 逻辑；四项 CI 全绿，`--merge`。正式两语料取证在 `795e89fc` 上执行。

### 三、六条判据实测（§4.2，全部 PASS）

**判据 1（主表）**：Java 与 native 的 oracle `DIGEST` 逐字节同：

| 语料 | 表 | count | keyfnv | bodyfnv |
|---|---|---:|---|---|
| npp | `FROM REFS` | 32870 | `2cd1456fed1c7446` | `f82629b345735a2` |
| npp | `TO REFS` | 18111 | `3f1970d58e41b7d1` | `9f08e5fb32f269a5` |
| node | `FROM REFS` | 396333 | `ea8752f74d5dbc77` | `c8346cb42540cdd2` |
| node | `TO REFS` | 188331 | `5baae8e3f83d1b40` | `69141e068bb66f4e` |

**判据 2（动态主表，按 `dbdump --list` 实枚举）**：npp **1 张**、node **8 张**（7 张 `BigRefList_*` + 1 张 `FromBigRefList_fffffffffffffffe`；不写死 npp 1 / node 7 预期）。

| 语料 | 表 | count | keyfnv | bodyfnv |
|---|---|---:|---|---|
| npp | `BigRefList_20000000003fcfa0` | 1707 | `5cd27938b9abf84a` | `536171264f5c3a7c` |
| node | `BigRefList_2000000001d4caa0` | 3714 | `c73de1128217fd72` | `7f43b109ab7b58aa` |
| node | `BigRefList_2000000004fc7d24` | 7281 | `2b3985d46d731319` | `4daf11a1ce8e6536` |
| node | `BigRefList_2000000004fc7d30` | 1962 | `4ee2e5a1c0752f2` | `bc5041f5869416cc` |
| node | `BigRefList_2000000004fc7d38` | 3335 | `d48227b3f9a141bd` | `b97838ce92a66db3` |
| node | `BigRefList_2000000004fc7d58` | 1919 | `79ca6c2807da60e7` | `67f2b3d3a225037b` |
| node | `BigRefList_2000000004fc7d68` | 2855 | `8c4a1fb59c059433` | `27e459b03ac3863d` |
| node | `BigRefList_200000000508e9ac` | 4302 | `35aa382bde4df312` | `3d038f1b617f184e` |
| node | `FromBigRefList_fffffffffffffffe` | 7629 | `b930eba084a2ee98` | `5211b367a966eaf1` |

**判据 3（索引兄弟 `#0`）**：npp 1 张 / node 8 张 `#0`；`TableRawDigest.java -StoredKeys` 两腿逐字节同、并与 `dbdump --verify` 一致（index-verify `VERIFIED (exit=0)`）；键多重集 == 主表 `Address` 列编码值多重集、索引行数 == 主表行数（`IDXSET ... equal=1 index==main`：npp 1707=1707；node 3714=3714、7281=7281、1962=1962、3335=3335、1919=1919、2855=2855、4302=4302、7629=7629）。`#0` count/keyfnv（bodyfnv 均 `cbf29ce484222325`）：

| 语料 | `#0` | count | keyfnv |
|---|---|---:|---|
| npp | `BigRefList_20000000003fcfa0#0` | 1707 | `6476220ee579ac80` |
| node | `BigRefList_2000000001d4caa0#0` | 3714 | `db3f5cb985f0b0e7` |
| node | `BigRefList_2000000004fc7d24#0` | 7281 | `c46ac26a0333be03` |
| node | `BigRefList_2000000004fc7d30#0` | 1962 | `8e1bf826ad72b141` |
| node | `BigRefList_2000000004fc7d38#0` | 3335 | `895f066e623bcc46` |
| node | `BigRefList_2000000004fc7d58#0` | 1919 | `7131eee2f1e16724` |
| node | `BigRefList_2000000004fc7d68#0` | 2855 | `80793097ebf95aa2` |
| node | `BigRefList_200000000508e9ac#0` | 4302 | `35511732bbb22ed9` |
| node | `FromBigRefList_fffffffffffffffe#0` | 7629 | `acf9027a07f57b6d` |

**判据 4（哨兵形态计数，两腿相同）**：

- npp：`FORM FROM_REFS rows=32870 null=0 zero=0 nonnull=32870 paired=0 orphanNull=0 leaked=0`；`FORM TO_REFS rows=18111 null=1 zero=0 nonnull=18110 paired=1 orphanNull=0 leaked=0`；`BigRefList_20000000003fcfa0 pairedNullRows=1 orphan=0`；`DYNFAMILY BigRefList_ registered=1 absent=0`、`FromBigRefList_ registered=0 absent=1`。
- node：`FORM FROM_REFS rows=396333 null=1 zero=0 nonnull=396332 paired=1 orphanNull=0 leaked=0`；`FORM TO_REFS rows=188331 null=7 zero=0 nonnull=188324 paired=7 orphanNull=0 leaked=0`；7 张 `BigRefList_*` 各 `pairedNullRows=1 orphan=0`；`DYNFAMILY BigRefList_ registered=7 absent=0`、`FromBigRefList_ registered=1 absent=0`。
- 两语料 `RESULT: PASS orphanNull=0 leaked=0 k1Unmapped=0 fallbackWarnings=0`。

**判据 5（无 JVM 读，四层 digest）**：对同一落盘库：

- npp：db sha256 `beaa461538da2b4bfe5730946b1a29b658209000b7c25bf255c81ed7d2ce1193`（19,857,408 B），main oracle 保留 3 张表 + index oracle 保留 1 张 `#0`，共 **4 个 oracle digest 条目**；每语料 4 份 oracle（两腿 × main/index）verify 全 `exit=0`、`RESULT: PASS`。
- node：db sha256 `0c7e9c25cd79c4be496c3c8dfa333b745d46345349a6558cdc0fa9e942e6b59d`（167,346,176 B），main oracle 保留 10 张表 + index oracle 保留 8 张 `#0`，共 **18 个 oracle digest 条目**；4 份 oracle verify 全 `exit=0`。
- 四层 = 表数 / 行数 / 逐键 `keyfnv` / 逐体 `bodyfnv`；两腿 Java oracle 与 native `dbdump --verify` 逐表一致且 `oracle: MATCH`。未用整文件 sha 或固定 `bytes` 作判据（db sha256 仅 provenance 头）；`oracle dropped` 全 0。
- 附加：两腿 read-trace 逐行相等（npp `MATCH lines=54421`、`TRACE-FNV` 同 `116b24c88dd89000`；node `MATCH lines=650733`、同一 `fd97d24cbdefc79c`），`invariants: MATCH`。

**判据 6（非退化，native 口径全量）**：

| 套件 | 全量实测（tests/failures/errors/skipped） | 失败集 | 锚点（DA220，`84238e0d`） | `new` / `gone` |
|---|---|---|---|---|
| `:DB:test` | 643 / 0 / 0 / 30 | 空 | 641 / 0 / 0 / 30 | 0 / 0 |
| `:SoftwareModeling:test` | 1205 / 0 / 0 / 4（全量首跑；见下） | 空 | 1196 / 0 / 0 / 3 | 0 / 0 |

- 两套件全量（无 `--tests` 过滤）挂 `native-mem.init.gradle` + `native-table-module.init.gradle`。`:DB:test` takes +2、failures/errors 0、skipped 30 不变。
- `:SoftwareModeling:test` 第 4 个 skip 为 `SignatureClusterProductWiringDiffTest#productWiringLegsAndNoJvmReadAgree`，原因是 `dbdump` 在 `build/rust-target/release` 而测试默认查 `native/ghidra-native/target/release/dbdump`（`skip message: dbdump was not built, so the JVM-free read is not verified in this run`），属环境路径问题；把 `dbdump` 暴露到默认路径后单测重跑 **1/0/0/0 PASS**，等价全套件 **1205 / 0 / 0 / 3**（另 3 skip：`dsPIC30FAssemblyTest#testAssemble_clr_b_W4`、`x86AssemblyTest#testAssemble_ADD_ECX_mEBX_n0x8m`、`CharsetInfoManagerTest#generateCharsetInfoFile`），takes +9。两套件失败集均空 → `new=0 gone=0`。

### 四、附加不变量与计数

- probe（读前）：native `pointQueries=18 maintenanceWrites=126 unsupportedIterators=1 servedRows=0 fallbackWarnings=0`；java 全 0。
- trace（读后）：native npp `pointQueries=1726`（+1708 = 1707 distinct + 1 负探针）、`maintenanceWrites=126`、`unsupportedIterators=1`、`servedRows=0`、`fallbackWarnings=0`；node `pointQueries=33023`（+33005 = 32997 distinct + 8 负探针）、其余同。
- `fallbackWarnings=0` 因 native `servedRows=0` 只记录不作证据（§一.3）；`unsupportedIterators=1` 与 DA230 基线 1 相同、不因本片增加（java 0）。
- `K1` 两腿 `unmapped=0 roundtripMismatch=0`；`K2` 各动态表 `dense=1 gaps=0`。

### 五、三处偏差（照实记）

1. **`nativeReferenceRowCodec` 无产品开关**：`ghidra.db.nativeReferenceRowCodec.enabled` 目前没有产品开关，两腿都传 `-D` 也不生效（`requested`）；两腿真实差异仅为索引读路径（`nativeL2IndexRow` java=false / native=true）与读入口序列；主表行等价由 `TableDigest`(Java) 对 `dbdump --verify`(Rust) 承担，**不称「两套实现逐行等价」**。
2. **native 腿 `servedRows=0`，`fallbackWarnings=0` 只记不作证据**：R4 点查计入 `pointQueries`、`#0` 的 `indexIterator` 走 `keyIterator()`（Java），未驱动 native 流式迭代；按规则 `fallbackWarnings=0` 仅在 `servedRows>0` 才算数，本轮记录原始值、不作证据、不算失败。
3. **probe 对负键表 `orphan=1` 属守卫瑕疵**：`ReferencesInvariantProbe` 的 `DYN` 行对 `FromBigRefList_fffffffffffffffe` 打 `pairedNullRows=0 orphan=1`，因伙伴表回查守卫写 `partnerKey >= 0`，把负键 `-2`（`Address.EXT_FROM_ADDRESS`，即 `fffffffffffffffe`）跳过只做 `orphan++`；`FORM FROM_REFS` 已正确计 `null=1 paired=1 orphanNull=0`、`DYNFAMILY` 计 `registered=1`、`RESULT: PASS`，两腿完全一致；判据 4 的形态计数相同成立。本单只登记不修探针。

### 六、机制类工具契约事实（换项目仍会踩，必须记）

1. **headless 日志前缀/后缀必须在归一化阶段剥，顺序不能反**：本环境 headless 日志行在 ` (GhidraScript)` 后还有尾随空格；`script_lines()` 若先剥后缀再删尾随空格，后缀不会命中，` (GhidraScript)` 会被带进 oracle 字段（首跑原文 `dbdump: oracle line 2 has a field without '=': (GhidraScript)`）。应先删尾随空格，再剥前缀/后缀（PR #66 修复）。
2. **负键表的键守卫不能用 `>=0`**：`FromBigRefList_fffffffffffffffe` 对应 `FROM REFS` 的 `Address.EXT_FROM_ADDRESS`（键 `-2` / `fffffffffffffffe`），伙伴表回查守卫写成 `partnerKey >= 0` 会跳过该行并误报 `orphan=1`；负键是合法地址键，守卫需按表族键域判断。

### 七、落点

1. 本条（`DA231`）；`DA-待定-ls7` / `DA-待定-ls7-m1` 末尾加状态追记（待发号状态由 `DA231` 承接）。
2. `design/l2-slice-references-design.md`：文首状态、§2.1 ①⑤、§4.1 `M1` 行改「已关账」；新增 §4.1.1「`M1` 结果」表。
3. `STAGE-INDEX.md`：§2 `LS-7` 行、§4 第 6 行、§4.1 `LS-7` 行改「`M0`/`M1` 已关账（DA231）」，`M2` 维持未开工。
4. `decision-log.md`：全局索引加 `DA231` 行；收号自检改「最大正式号 `DA231`、首个可用 `DA232`」；`DA-待定-ls7`（及 `DA-待定-ls7-m1`）标注已被 `DA231` 关账。

### 八、残余

- `M2`（写路径，行级）未开工；`M3` 出口未开工。
- 开关骨架与单测未落（片设计 §6 仍是建议）；`nativeReferenceRowCodec` 无产品开关。
- 探针负键守卫瑕疵（§五.3）只登记未修；日志归一化缺陷已随 PR #66 修。
- 证据落盘在 `build/ls7-m1/evidence/{npp,node}/{java,native}/`（含 `verify.txt` / `main-oracle.txt` / `rawkey-oracle.txt` / `read-trace.txt` / `invariants.txt` / `report.md` 等），**未入仓**；非退化全量日志与 summary 同目录。
- `:SoftwareModeling:test` 全量首跑第 4 skip 的 `dbdump` 默认路径差异已按单测重跑澄清（§三判据 6）。

---

## DA232 `LS-6` `M2` 关账（Function 域写路径：`Function Data` / `Thunk Functions` 两 symbolID 主表接线、子块行键复用修复、D3 三条式）（2026-12-22）

**日期**：2026-12-22　**基线**：`c408e63d`（`master`；`M2` 期间入库 PR #68、#69、#70）
**状态**：`LS-6` `M2` **已关账**（`M0`/`M1` 保持已关账）；`M3` 未开工。本单 **docs-only**，不改代码/ABI/`.gbf` 布局/开关默认，**不动 `LS-7`/`LS-8` 已关账正文**，不改历史 DA 正文。
**编号**：`DA232`。收号自检（2026-12-22，`c408e63d`）：`decision-log*.md` 内最大正式号为 `DA231`（2026-12-22 `LS-7` `M1` 关账单），`DA232` 未被占用（仅 `decision-log.md`「首个可用号」的前向引用里出现 `DA232`，无正文条目）；与 `decision-log.md` 索引「首个可用号」一致。

### 一、裁定（先钉口径）

1. **`M2` 关账判据**＝D3 三条式实测全中：两语料 `main-digest` / `index-digest` / `payload` 全 `MATCH` + native 腿写计数如实 + 索引行数 == 主表 + 8 次 `dbdump --verify` 全 exit 0；单测与 Rust 测试全绿。未放宽判据、未改判据去凑结果。
2. **范围**：只接 `Function Data` 与 `Thunk Functions` 两条 **symbolID 主表**；**标签两表未接**（D1 裁定，另开一单）；`forSchema` **未碰**（D6）。
3. **子块行键复用缺陷按真实产品缺陷记账**（PR #70），修法用既有导出、**ABI 未 bump**；`MasterTable.flush()` 未动。
4. **已知边界如实登记**（§八），不因关账而抹掉：已坏库不自愈、`recordCount` 相邻缺口未动、`Calling Convention ID` 原始值不可经公开 API 钉死、undo/redo strict 未纳入。
5. 本单不改代码、ABI、`.gbf` 布局、开关默认；`M3` 未开工；历史 DA（含 `LS-7`/`LS-8` 关账正文）一律不改。

### 二、`M2` 入库（PR #68–#70）

| PR | 内容 | 规模 | master |
|---|---|---|---:|
| #68 | 产品接线：function native-row 开关接进两个 symbolID adapter | 6 文件 +519/−18 | `149a0dba` |
| #69 | 写腿工具：function write-leg pair tooling | 3 文件 +750/−0 | `9cfe9535` |
| #70 | 子块行键复用修复（stale `Sub Memory Blocks` key mark 复用 key 0） | 5 文件 +693/−14 | `c408e63d` |

- 产品接线只覆盖 `Function Data` / `Thunk Functions`；标签两表（`Function Tags` / `Function Tag Map`）留在 D1 另一单。
- PR #70 同时经 `-RefreshBaseline` 流程刷新 `thin-shell-baseline.json`（`entryCount=555` 未变、`grown=0`）。

### 三、修前/修后对照（子块行键复用缺陷）

| 项 | 修前 | 修后 |
|---|---|---|
| npp java 腿重开 | 崩 `Collections.sort(null)` | 正常 |
| npp 落盘快照 | `blocks=9 subs=15 parentKeys=8 orphanBlocks=1` | `blocks=9 subs=16 parentKeys=9 orphanBlocks=0` |
| npp `Sub Memory Blocks` | `key=0` 的 Parent ID 已被改成 **15**（Header 子行被覆盖） | `key=0` 的 Parent ID 仍为 **0**；新块 `key=15` 子行 `key=15` |
| node | — | `blocks=9 subs=14 parentKeys=9 orphanBlocks=0`（导入基线 13 子行，非 15） |

### 四、根因链与修复

- **根因链**：内核按 master 第 7 列 `maxKey` 分配 → 该列落盘为 `INT64_MIN` → `INT64_MIN+1=0` → `gn_table_put` 的 insert-or-replace **覆盖 `key=0`**；上游是内核行 key **未回灌** Java `TableRecord.maxKey`，采纳新根把记录置 dirty，`MasterTable.flush()` 把旧值盖回。
- **修复**：Rust `alloc_put_key`（分配键被占用时取树内**真实最大键 +1**，用既有导出、**无新 API**）+ Java `Table.updateMaxKeyFromNative` / `NativeMemoryView.adoptMaxKeyFromNative` / `MemoryMapDBAdapterV3Base` 建块成功后调用；`MasterTable.flush()` **未动**。

### 五、D3 三条式实测与单测

- 两语料 `main-digest` / `index-digest` / `payload` **全 `MATCH`**（npp `Function Data` **8,359**、node **64,899**）。
- native 腿：`rowWrites=29 rowReads=20 nativeDecodes=20 javaDecodes=0 writeRefused=0 deleteRefused=0`、`fallbackWarnings=0`、`unsupportedIterators=1`。
- 索引行数 == 主表：`thunk_main=1 thunk_index=1`。
- **8 次 `dbdump --verify` 全 `exit 0`**。
- 单测：`FunctionNativeRowWiringTest` **5/0/0/0**（独立 job，**非 CI 过滤漏跑**）；Rust 新增 **3 例全过**；`cargo test` **678 lib 无 FAILED**。

### 六、门禁读数变化

- `unexempted` 由 **857 → 858**：新增 `createBlockRowsThroughKernel` 的 R2 计数 **1→2**，经 `-RefreshBaseline` 流程刷新 `thin-shell-baseline.json`；`entryCount=555` 未变、`grown=0`。
- `baseline=555`；`mem-regression` **151/0/0/0**。

### 七、机制类契约事实（换项目仍会踩，必须记）

1. **ABI 未 bump 时构建产物必须同源**：jar 与 `.so` 的 **build-id 必须对上**，否则新旧混编会在运行时出现无法归因的行为差异。
2. **键守卫不能用 `>=0`，且「分配键」不能假定未占用**：负键是合法键（`>=0` 会误跳过合法行）；分配路径必须按「该键可能已被占用」处理，取树内真实最大键 +1，而不是假定分配结果空闲。

### 八、已知边界

- **已坏库不自愈**：被覆盖的 Header 子行回不来；下一次 `add` 会把第 7 列抬正，块 0 仍孤儿。
- `recordCount` 相邻缺口未动。
- `Calling Convention ID` 原始值不可经公开 API 钉死。
- undo/redo strict 未纳入。

### 九、落点

1. 本条（`DA232`）。
2. `design/l2-slice-function-design.md`：文首状态、§4.1 `M2` 行改「已关账」；新增 §4.1.2「`M2` 结果」表。
3. `STAGE-INDEX.md`：`LS-6` 行改「`M0`/`M1`/`M2` 已关账、`M3` 未开工」。
4. `decision-log.md`：全局索引加 `DA232` 行；收号自检改「最大正式号 `DA232`、首个可用 `DA233`」。

### 十、残余

- 标签两表接线**待另单**（D1）。
- `forSchema` **独立小单**（D6）。
- `nativeReferenceRowCodec` **无开关**（不属本片）。
- `M3` 出口未开工；undo/redo strict 未纳入（§八）。

---

## DA233 `LS-6` `M3` 关账（Function 域出口取证：两语料 digest 差分对、跨引擎互读、表数对账、非退化复跑）（2026-12-22）

**日期**：2026-12-22　**基线**：`38e38761`（`master`；`M3` 期间入库 PR #72、#73）
**状态**：`LS-6` `M3` **已关账** ⇒ **全片 `M0`–`M3` 关账**。本单 **docs-only**，不改代码/ABI/`.gbf` 布局/开关默认，**不动 `LS-7`/`LS-8` 已关账正文**，不改历史 DA 正文。
**编号**：`DA233`。收号自检（2026-12-22，`38e38761`）：`decision-log*.md` 内最大正式号为 `DA232`（2026-12-22 `LS-6` `M2` 关账单），`DA233` 未被占用（仅 `decision-log.md`「首个可用号」的前向引用里出现 `DA233`，无正文条目）；与 `decision-log.md` 索引「首个可用号」一致。

### 一、裁定（先钉口径）

1. **`M3` 关账判据**＝片设计 §4.2 五条全过 + 加项掩码比对取真跑 `MASKED-IDENTICAL` + 表数对账 + 非退化复跑失败集 `new=0 gone=0`。首跑 `MASKED-DIFF` **不作关账依据**，只作缺陷发现。
2. **取真跑为准**：首跑暴露的 `Composite Data Types#8` 差异经归因为**工具计数口径 + 取证负载自身随机性**，修 payload 与 nondegradation 脚本后重跑取真跑，两语料 `MASKED-IDENTICAL`。
3. **标签两表不在本片 `M3` 出口内**（随 D1 另单，§4.2 第 2 条订正），**不写通过**。
4. **`Function Data` 的 `bodyfnv` 变化不是差异**：返回类型从自建结构体换成既有类型，**两腿始终相同**。
5. 本单不改代码、ABI、`.gbf` 布局、开关默认；历史 DA（含 `LS-7`/`LS-8` 关账正文）一律不改。

### 二、`M3` 入库（PR #72–#73）

| PR | 内容 | 规模 | master |
|---|---|---|---|
| #72 `docs/ls6-m3-exit-evidence` | 出口取证工具 + 设计订正 + README | 4 文件 +1041/−17（设计订正 +39/−17、README +116、`run-ls6-function-m3-pair.sh` +658、`run-ls6-m3-nondegradation.sh` +228） | `b9b65c0e` |
| #73 `fix/ls6-m3-payload-and-anchors` | payload 返回类型与 nondegradation 锚点/skip 名单 | 2 文件 +171/−12（`FunctionWritePayload.java` +102/−11、`run-ls6-m3-nondegradation.sh` +69/−1） | `38e38761` |

### 三、首跑与取真跑

| run | 结果 | 读数 |
|---|---|---|
| 首跑 `51050294492` | §4.2 五条全过；加项 **`MASKED-DIFF`** | 两语料 `diffRows=13 maskedRows=13 unmaskedRows=0 lenDiff=2` |
| 取真跑 `51064354380` | 两语料 **`MASKED-IDENTICAL`** | npp `tables=100 compared=74 diffRows=12 maskedRows=12 lenDiff=0`；node `tables=114 compared=88 diffRows=12 maskedRows=12 lenDiff=0` |

### 四、归因（首跑 `Composite Data Types#8`）

- `Composite Data Types#8` 是**零列索引表**（`fields=` 空、键 `0x33=IndexField(Long,Long)` 定长 16B），两腿行体均空体。
- 工具 `lenDiff` 计的是**单边键**而非字节——名字叫 len，数的不是字节，首跑 `lenDiff=2` 由此而来。
- `#3`（Category 索引）`lenDiff=0` 证明**主键与 Category 相同**，变的是列 8 `Source Data Type ID`；列 8 落在掩码窗口 `[n-32,n-8)` 内（覆盖列 8/9/10）。
- **实际原因**：`M2` 写腿新建 `LS6M2-RET` 走 `UniversalIdGenerator.nextID()` **每 JVM 随机**，属「**掩码字段经由索引键泄漏**」，**每次必现**，与 `maxKey`/`alloc_put_key` 无关（同 run `Memory Blocks`/`Sub Memory Blocks` 掩码全绿）。

### 五、修复

1. **payload 不新建 datatype**：16B 返回值改用既有 `IMAGE_RESOURCE_DATA_ENTRY`，两腿 `satisfied=true`；manifest `unid` npp `3453bc161fe13deb`、node `3453bc1c35017ca9`，**同语料两腿逐字相同**。
2. **`run-ls6-m3-nondegradation.sh` 锚点回退**：不传基线时按「锚点数字 + 内置已知 skip 名单（DB 30 / SM 3，取自 run `51050294492`）」判定；**传基线仍按基线**。

### 六、判据读数（取真跑）

- 两语料 `main-digest` / `index-digest` / `payload` **全 `MATCH`**（`Function Data` **8,359 / 64,899**）。
- `cross-engine MATCH`（关行级两开关、全局三开关开）。
- `table-count MATCH tables=100 / 114`，且**逐表 oracle == `dbdump --list`**。
- **8 次 `dbdump --verify` 全 `exit 0`**。
- nondegrade：`:DB:test` **643/0/0/30**、`:SoftwareModeling:test` **1210/0/0/4**（锚点 `1205/0/0/3`，额外 skip 仅 `SignatureClusterProductWiringDiffTest#productWiringLegsAndNoJvmReadAgree`），失败集 **`new=0 gone=0`**。

### 七、口径说明（`bodyfnv` 变化）

- `Function Data` 的 `bodyfnv` 与本片上一轮不同（npp `f5489d0b…` → `14cd5014…`，node `f5d1a867…` → `346d082f…`），原因是返回类型从自建结构体换成既有类型。
- **两腿始终相同，不是差异**；不因该变化放宽 digest 判据。

### 八、门禁

- `unexempted=858`（**未再变**）、`baseline=555`、`declarations/exports=321/321`、`mem-regression` 151/0/0/0、Rust **678 passed**。

### 九、机制类契约事实（单列）

1. **计数器的名字要和它真正数的东西一致**：`lenDiff` 数的是**单边键**却叫 len，首跑因此把「键集合单边差」读成「字节长度差」，归因多绕一层。
2. **取证负载自身必须确定**：负载用 `UniversalIdGenerator.nextID()` 这类每 JVM 随机的值，会把随机性伪造成「产品差异」，且每次必现。

### 十、落点

1. 本条（`DA233`）。
2. `design/l2-slice-function-design.md`：文首状态改 `M3` 已关账（全片关账）、§4.1 `M3` 行改「已关账」；新增 §4.2.1「`M3` 结果」表。
3. `STAGE-INDEX.md`：`LS-6` 行改 `M0`–`M3` 全关账并附判据数字。
4. `decision-log.md`：全局索引加 `DA233` 行；收号自检改「最大正式号 `DA233`、首个可用 `DA234`」。

### 十一、残余

- 标签两表随 **D1 另单**、未纳入 `M3`。
- undo/redo strict 未纳入。
- 掩码只套既有 **7 组**、未扩。
- 证据只在 CI artifact `ls6-m3-pair` / `ls6-m3-nondegradation`，未入仓。

## DA234 `LS-7` `M2` 前置补口径 + 开关骨架（References 域：§4.4 判据与接线口径落文、`ReferenceNativeRowSwitch` 七格计数骨架、零产品调用点）（2026-12-22）

**日期**：2026-12-22　**基线**：`042aebed`（`docs/ls7-m2-close`，即 docs 补口径单合入后的 `master`；合并前 `master` 为 `726f5c15`）
**状态**：`LS-7` `M2` **前置已落、骨架就位、接线未开工**。本单产品**零调用点**；ABI `0x0001_0006`、`.gbf`、schema 全未动，不碰 `reloc/**` 与 `LS-6` 关账内容。
**编号**：`DA234`。收号自检（2026-12-22）：`decision-log*.md` 内最大正式号为 `DA233`（2026-12-22 `LS-6` `M3` 关账单），`DA234` 无正文占用；与 `decision-log.md` 索引「首个可用号」一致（docs 补口径单本身不发号，见 §二）。

### 一、裁定（先钉口径）

1. **骨架单先于接线单、两单不合并**（§4.4.9）：本单只落开关 + 七格 + 拒绝通道 + 单测，**产品零调用点**。
2. **本单不落 `forSchema` 分类器**：§4.4.9 第 1 条只列「开关（默认 `false`）+ 六格 + `rowDeletes` + 零调用点 + 单测」并要求形态照 `LS-6` `M0`，而 `LS-6` `M0` 的分类器由 D6 另立单（`DA232` 残余同处置）；§4.4.2 的 `forSchema(Schema)` 只描述接线点形态。故本单在 `isEnabled()` 上门控，分类器若须先落另立小单。
3. **七格与偏离**：`rowWrites`/`rowDeletes`/`rowReads`/`nativeDecodes`/`javaDecodes`/`writeRefused`/`deleteRefused`；`rowDeletes` 是 §4.4.1 对 `LS-6` 六格的**刻意偏离**（反空真值需要成功删除计数），只破这一格。
4. **`maintenanceWrites`/`fallbackWarnings` 不落本域**：沿用 DA230 全局口径只读、不按域归因、不写 0。
5. **开关关时计数入口惰性**：本单无调用点，门只能落在类内；否则「全 0」是空真值（§4.4.1 反空真值门，`M1` 的 `servedRows=0` 教训）。
6. **拒绝只捕 `IOException`**：计后原样重抛；运行期异常上抛不入计数；`writeRefused` 两因共用一格，靠 `REFUSE reason=` 区分，该行打印一次、由 headless 侧同时写 `invariants.txt` 与 stage 日志（§4.4.5，owner 裁定 2026-12-22）。**`reason` 取值集合（owner 定名 2026-12-22）＝`storage-io`（存储层 `IOException`，写/删同用）与 `null-sentinel-no-dyntable`（`Ref Data = NULL` 无动态表，§4.4.6）**，两者都写成开关类常量、不散落裸字符串；新增取值须先同步 §4.4.5 那一行。
7. **docs 补口径单不发号**：它只落 §4.4 判据、不落产品；由本条一并说明，不另占号。

### 二、docs 补口径单（不发号，分支 `docs/ls7-m2-close` = `042aebed`）

- 2 文件 +208/−16：`design/l2-slice-references-design.md` 新增 §4.4（§4.4.1 判据八条 + 反空真值门三条、§4.4.2 接线点、§4.4.3 写路径 W1–W9、§4.4.4 两腿构造、§4.4.5 拒绝字段、§4.4.6 NULL 写侧、§4.4.7 动态表名识别、§4.4.8 负键守卫、§4.4.9 单序）；`rust-core-boundary-contract.md` §10.8 状态行与义务 4/5/6 订正。
- **基线事实**：`726f5c15` 的 `master` **尚无 §4.4**（只有 §4.1/§4.1.1/§4.2/§4.3），补口径单未合并；本单以 `042aebed`（合入后的树，父提交即 `726f5c15`，可快进）为基线，patch 依赖该单先合。

### 三、骨架单落地（产品 2 文件 + 单测 1 文件）

| 文件 | 性质 | 规模 |
|---|---|---|
| `SoftwareModeling/src/main/java/ghidra/program/database/references/ReferenceNativeRowSwitch.java` | 新增，package-private `final`，镜像 `FunctionNativeRowSwitch` | 218 行 |
| `SoftwareModeling/src/main/java/ghidra/program/database/references/ReferenceDBManager.java` | 增 `nativeRowWiringCounts()`（`public static`，不进 `ReferenceManager`） | +18 行 |
| `SoftwareModeling/src/test/java/ghidra/program/database/references/ReferenceNativeRowWiringTest.java` | 新增单测 | 256 行 |

- 开关名 `ghidra.db.nativeReferenceRowCodec.enabled`，默认 `false`。
- `countersText()` 顺序：`rowWrites rowDeletes rowReads nativeDecodes javaDecodes writeRefused deleteRefused`；`WIRING-COUNTS adapter|manager` 行供 `wiring-counts.txt`。
- 与 `LS-8`/`LS-6` 的差别只在「门在类内」与「多 `rowDeletes`」；语义仍是取证门，不是第二存储路径选择器。

### 四、单测（4 例）

| 例 | 断言 |
|---|---|
| `testSwitchDefaultsOffAndLeavesEveryCounterUntouched` | 属性缺省 / 显式 `false` ⇒ `isEnabled()==false`；七个入口各调一次后七格与 `countersText()` 逐字不变 |
| `testSwitchOnCountsEveryCell` | 打开后每个入口 +1；`recordIndexDecode(true/false)` 分别落 `nativeDecodes`/`javaDecodes`；`writeRefused`/`deleteRefused` 互不串格 |
| `testSuccessfulDeleteMovesRowDeletesOnly` | `recordRowDelete()` 只增 `rowDeletes`，`deleteRefused`/`rowWrites`/`writeRefused` 不动 |
| `testEnablingTheSwitchChangesNoRowData` | `ProgramDB` 上写一条引用，行文本（键 / `Number of Refs` / `Ref Data` hex）在开、再关三态下逐字同；开关开时再写一条，七格不动 ⇒ **零产品调用点**的活体自证 |

- **未执行**：环境无 JDK（`java`/`javac` 均 `command not found`），单测**未跑**，不声称通过。
- 行数据例沿用 `LS-6` 形态：`ProgramDB` 需原生 buffer manager，缺 DLL 时 `Assume` 跳过；前三例不依赖 DLL。

### 五、静态校验

- 括号/花括号配平（剥注释与字符串后计）：`ReferenceNativeRowSwitch` `{}` 26/26、`()` 64/64；`ReferenceNativeRowWiringTest` `{}` 20/20、`()` 154/154；`ReferenceDBManager` `{}` 432/432、`()` 1113/1113。
- API 对照：`DBHandle()` / `getNativeBufferMgrHandle()`（`DBHandle.java:64`/`:402`，public）、`DomainObjectAdapterDB.getDBHandle()`（`:189`，public）、`AddressMap.getKey(Address,boolean)`、`FromAdapter.FROM_REFS_TABLE_NAME`/`REF_COUNT_COL`/`REF_DATA_COL`、`Table.getRecord(long)`、`DBRecord.getIntValue/getBinaryData`、`ReferenceManager.addMemoryReference/getReferencesFrom`（`ReferenceManager.java:85`/`:296`）。
- `bash -n`：本单不动任何 shell 脚本（N/A）；Java 缩进 tab、行宽 ≤100。

### 六、判据覆盖自检（§4.4.1 判据 4 + 5 + 6）

| 判据 | 七格是否覆盖 | 结论 |
|---|---|---|
| 4 内核接收（`nativeDecodes > 0`） | **覆盖**：`recordIndexDecode(true)` 专记该信号 | 成立；接线前实测 0 属未接线，不作通过 |
| 5 计数匹配 manifest（`rowWrites`/`rowDeletes` 期望次数、`writeRefused=0`、`deleteRefused=0`） | **覆盖**：四格齐备，分母由 `store-manifest.json` 声明 | 成立 |
| 6 载荷期望行数断言（写后主表与每张 `#0` 的 `count` == manifest 声明值） | **不覆盖**：七格记「动作次数」，无任何一格记「表行数」 | **缺口如实登记**：判据 6 需 `Table.getRecordCount()`/`dbdump --list` 的逐表读回与 manifest 比对，属 `M2` 取证脚本与接线单的读回断言；§4.4.2 未把该通道列进本域计数器，本单**不自行扩展** |

### 七、落点

1. 本条（`DA234`）。
2. `design/l2-slice-references-design.md` §4.1 `M2` 行状态改「`M2` 前置已落：§4.4 补口径 + 开关骨架 `ReferenceNativeRowSwitch` 就位（DA234）；接线未开工」；§4.4.5 增「`reason` 取值集合：`storage-io` / `null-sentinel-no-dyntable`，新增取值须先同步本行」，§4.4.6 的 token 归一为该集合。
3. `STAGE-INDEX.md`：§2 `LS-7` 行、§4 第 6 行、§4.1 `LS-7` 行均改「`M2` 前置已落、骨架就位、接线未开工（DA234，2026-12-22）」，并把「`M1` 期间没有产品开关」与现状分开。
4. `decision-log.md`：全局索引加 `DA234` 行；收号自检改「最大正式号 `DA234`、首个可用 `DA235`」。

### 八、残余

- **接线未开工**：§4.4.3 的 W1–W9、§4.4.2 读侧接点、`REFUSE` 行落 `invariants.txt` 的脚本侧读取，均留接线单。
- **`forSchema` 未落**：接线单若需按 schema 分类，另立小单（§4.4.2 形态）。
- **翻默认另立单**（DA215）。
- **§4.4.8 探针缺陷**（`ReferencesInvariantProbe` 的 `partnerKey >= 0`）按 owner 授权单列 PR，本单未动。
- **单测未执行**（无 JDK），不写「通过」。

---

## DA235 `LS-7` `M2` 关账（References 域写路径：W1–W9 接线、写腿判据七条、内核字段键父项删除修复）（2026-12-23）

**日期**：2026-12-23　**基线**：`1d414158294941babce9aa38b27e4f7e38f9c443`（`master`；`M2` 期间入库 PR #75–#82）
**状态**：`LS-7` `M2` **已关账**（`M0`/`M1` 保持已关账）；`M3` 未开工。本单 **docs-only**，不改代码/ABI/`.gbf` 布局/开关默认，**不碰 `LS-6`/`LS-8` 已关账正文**，不改历史 DA 正文。
**编号**：`DA235`。收号自检（2026-12-23，`1d414158`）：`decision-log*.md` 内最大正式号为 `DA234`（2026-12-22 `LS-7` `M2` 前置补口径 + 开关骨架单），`DA235` 未被占用（仅 `decision-log.md`「首个可用号」的前向引用里出现 `DA235`，无正文条目）；与 `decision-log.md` 索引「首个可用号」一致。

### 一、裁定

1. **`M2` 关账判据**＝§4.4 判据七条全过（含 B1–B10 共 28 项 step）＋ 非退化分母如实 ＋ 拒绝两格标注空真值；未放宽判据。
2. **内核字段键父项删除按真实内核缺陷修复**（PR #82），不是入参非法、与零列索引无关；修后 `fallbackWarnings` 4→0、digest 不变。
3. **`storage-io` 只有代码审阅证据**（无故障注入缝），不写「已验证」。
4. 本单不改代码、ABI、`.gbf` 布局、开关默认；`M3` 未开工；历史 DA（含 `LS-6`/`LS-8` 关账正文）一律不改。

### 二、入库链（PR #75–#82）

| PR | 内容 | 规模 | master |
|---|---|---|---|
| #75 | `LS-7` `M2` 补口径单（§4.4 判据表、W1–W9 写面、反空真值门、`rowDeletes` 为对 `LS-6` 六格的刻意偏离） | 2 文件 +208/−16（docs） | `96c2ba81` |
| #76 | 开关骨架（`ReferenceNativeRowSwitch` 七格、两 token `storage-io`/`null-sentinel-no-dyntable`、`nativeRowWiringCounts()` 零产品调用点） | 7 文件 +590/−7 | `83b6eb0a` |
| #77 | `M1.1` 探针负键修复（`partnerKey>=0` 与 `-1` 哨兵双缺） | 2 文件 +81/−26 | `3f41875f` |
| #78 | `M2` 接线（W1–W7 + `RefListV0` 注释，W8/W9 经适配器漏斗只计一次） | 6 文件 +725/−56 | `5ebcf40c` |
| #79 | 写腿工具 | 5 新文件 +2558 | `9c9e64ab` |
| #80 | 工具三处根因修复（负键共用列表、1704/6802 模型、`#0` 走 `getIndexedColumns`+`indexIterator`） | +683/−152 | `b0636431` |
| #81 | 工具第四处 + 三层拆分（`anchor()` 方向参数、`anchorMatches`/`acctMatches`/`shapeMatches`/`mergeMatches` 四独立布尔） | +192/−58 | `2053cc25` |
| #82 | 内核字段键父项删除 | 3 文件 +765/−55（`engine.rs` +427/−36、`fieldnode.rs` +7、`tests.rs` +331/−19） | `1d414158` |

### 三、`M1.1` 补证读数（run `51086343993`）

- node：`DYN name=FromBigRefList_fffffffffffffffe rows=7629 first=0 last=0x1dcc gaps=0 pairedNullRows=1 orphan=0`（**修前 `orphan=1`**）。
- npp 修前/修后 `invariants` **逐字节相同**（java `0b603ee9…`、native `53d8e37d…`）。
- 两语料 `FORM` 与 DA231 一致。

### 四、`M2` 出口判据（run `51134786251`，两语料 `RESULT: PASS`）

1. **表集**：npp `table-set count=6`（main 5 + index 3 条 digest，`FROM REFS 34573`、`TO REFS 21514`、`BigRefList_…3fcfa0 1707`、`BigRefList_…31000040 1700`、`FromBigRefList_…fffe 1701`）；node `table-set count=18`（`FROM REFS 398036`、`TO REFS 191734`、7 张既有 BigRef `3714/7281/1962/3335/1919/2855/4302`、`…31000040 1700`、`…fffe 9329`）；两腿 digest 逐字节相同。
2. **解码**：`nativeDecodes=1704`（两语料）。
3. **写/删/读**：`rowWrites=1718 rowDeletes=5113 rowReads=1710 javaDecodes=0`，B1–B10 共 28 项 step 全 PASS；`B6 big-delete-to-empty` 1700 写 3403 删（`uniform=true stepWrites=1 stepDeletes=2 lastWrites=0 lastDeletes=3`），`B7 remove-all-from` 0 写 1702 删。
4. **逐表 count 两路**（`getRecordCount` 与 `dbdump --list`）全部相等；两张删空表 `…31000020`/`…31000030` 及 `#0` 均 `ABSENT` 非 0；`count-dyn_neg` npp 1701 / node 9329。
- **判据 5（非退化）分母**：npp `main 4+1=5 / index 2+1=3 / entries=8`；node `main 10+1=11 / index 8+1=9 / entries=20`。
6. **verify**：两语料×两腿×main/index 共 **8 次** `RESULT: PASS`、exit 0，`index-verify: VERIFIED`。
7. **fallback**：native 两语料 `fallbackWarnings=0 unsupportedIterators=1`（java 结构性 0 不作证据）。
- **拒绝两格**：`writeRefused=0 deleteRefused=0`、`REFUSE-lines=0`，标「**空真值，不作通过证据**」。

### 五、内核发现与修复（单列）

- `LS-7` 首次把索引树删到只剩根叶，native 两语料 `fallbackWarnings=4`，四条 `gn_table_delete_fieldkey failed: error -4: field-key leaf removal pending`。
- **归因**：`-4` 是 `GN_E_ILLEGAL_ARG`，但触发点是 `engine.rs:2097-2101` 的 `remaining==0 && !path.is_empty()`，注释自述「need parent entry removal (deleteEntry) -- next batch」——是**内核未实现的父项删除分支**，不是入参非法（FFI 检查全过），与零列索引无关（guard 不读列数），变长键测试里同一条拒绝也被断言过。
- 四条告警是**四次独立行删除被拒**，不是重复计数；叶位归因是按 buffer 16KB/16B 条目推算，告警不带键，报告已标推算。
- **修复后** `fallbackWarnings` **4→0**；digest 与第三轮完全一致（未因父项删除变化）；`cargo` **678→683**、`cargo fmt --check` OK。

### 六、机制类事实（单列，不混进判据）

1. `LS-6`/`LS-8` 的 `fallbackWarnings=0` 是「**没被走到**」，不是「可用」——它们的负载从未把索引树删到根叶；`LS-7` 是首次触发。写明这一点，否则会误判读路径已全绿。
2. `X#0` **不是独立存储的表**：native reader 按 master record 的 `indexedColumn` 合成标签，Java 侧索引后备表沿用主表名，所以 `getTable(name+"#0")` 必 null；正确探法是 `getIndexedColumns()` + `indexIterator(0)`。
3. `addExternalEntryPointRef` 固定写 `Address.EXT_FROM_ADDRESS`（键 −2），全程序共用一张 from 列表，源库是否已有行必须写前读取后再定期望。
4. 工具侧四个缺陷全是**判据自己写错**（负键哨兵、增量未扣既有行、`#0` 探错路径、锚点方向单一），无一处产品差异；每次都在预检停住，未产出假通过。

### 七、残余

- 拒绝两格为**空真值**。
- `storage-io` **无故障注入缝**（只有代码审阅证据）。
- **按域归因未做**。
- `M3` 未开工。
- 证据仅在 artifact，未入仓。

### 八、落点

1. 本条（`DA235`）。
2. `design/l2-slice-references-design.md`：文首状态、§4.1 `M2` 行改「已关账」；新增 §4.1.2「`M2` 结果」表。
3. `STAGE-INDEX.md`：`LS-7` 三处行（§2 编号、§4 第 6 行、§4.1 详情）改「`M0`/`M1`/`M2` 已关账、`M3` 未开工」。
4. `decision-log.md`：索引加 `DA235` 行；收号自检改「最大正式号 `DA235`、首个可用 `DA236`」。

---

## DA236 `LS-7` `M3` 关账（References 域出口取证：干净同源、五条判据、跨引擎重开；`LS-7` 全片 `M0`–`M3` 结束）（2026-12-23）

**日期**：2026-12-23　**基线**：`e19a0538d5999665fed0ee21268a385f548e04df`（`master`；`M3` 入库 PR #84）
**状态**：`LS-7` `M3` **已关账** ⇒ **全片 `M0`–`M3` 结束**。本单 **docs-only**，不改代码/ABI/`.gbf` 布局/开关默认，**不碰 `LS-6`/`LS-8` 已关账正文**，不改历史 DA 正文。
**编号**：`DA236`。收号自检（2026-12-23，`e19a0538`）：`decision-log*.md` 内最大正式号为 `DA235`（2026-12-23 `LS-7` `M2` 关账单），`DA236` 未被占用（仅 `decision-log.md`「首个可用号」的前向引用里出现 `DA236`，无正文条目）；与 `decision-log.md` 索引「首个可用号」一致。

### 一、裁定

1. **`M3` 关账判据**＝§4.5 判据 1–5 全过 + 附加项全过；两语料 `RESULT: PASS`、四份腿报告也全 PASS。任一不中即 `FAIL`，未降级成 warning。
2. **干净同源先行**：`.so` / `DB.jar` / `SoftwareModeling.jar` 与 `ghidra.native.kernel.sha256` 三处一致，`kernel-consistency-{npp,node}.txt` 均 `verdict: MATCH`；不满足则整轮作废。
3. **判据 4 只套既有 7 组掩码**，未扩；`diffRows/maskedRows/unmaskedRows/lenDiff` 必须全 0。
4. **`SM` 例数差 `+15` 已归因**（§五），不留成无解释的漂移。
5. 本单不改代码、ABI、`.gbf` 布局、开关默认；历史 DA（含 `LS-6`/`LS-8` 关账正文）一律不改。

### 二、入库与门禁

- PR #84（`e19a0538`）：4 文件 +1471/−3——设计新增 `§4.5 M3 出口判据`（+72/−3）、`docs/programdb/tools/ls7-m3/` pair **978 行**、nondeg **306 行**、README **115 行**。
- 门禁：`cargo` **683**、`unexempted=858`、`baseline=555`、`declarations/exports=321/321`。

### 三、干净同源（run `51204098689`）

| 项 | 值 |
|---|---|
| `.so` | `a0e35f15…0ba8` |
| `DB.jar` | `16b57b72…7a23` |
| `SoftwareModeling.jar` | `9977a2c7…daca` |
| `ghidra.native.kernel.sha256` | 三处一致 |
| `kernel-consistency-{npp,node}.txt` | 均 `verdict: MATCH` |

### 四、出口判据（两语料 `RESULT: PASS`，四份腿报告也全 PASS）

1. `main-digest MATCH`、`index-digest MATCH`、`invariants MATCH`（npp **12 行** / node **24 行**）、`read-trace MATCH`（npp **66,343 行**、node **662,646 行**，`TRACE-FNV data-only` 分别 **`7cff9e5dcd4865fe` / `1ab84bd6e0295dc3`**）。
1d. **跨引擎重开**（关两行级开关、C7 三全局 true）：四腿 `db-sha before/after` 完全相同（npp legA `00caa2a9…5351`、legB `eb521709…fd49`；node legA `71263248…9c28`、legB `74d55a6e…61e3`），重开前后 digest 均 MATCH。
2. `table-count`：npp **104/104**、node **116/116**，`table-count`/`rows-vs-oracle`/`dynamic-index-parity` 全 MATCH；动态表实枚举 npp **3 主 + 3 索引**、node **9 主 + 9 索引**；`FromBigRefList_fffffffffffffffe` 两语料均 **PRESENT**（**1701 / 9329**）。
3. **8 次 `dbdump --verify` 全 `exit 0`、`RESULT: PASS`**，四层 digest，**未用整文件 sha**。
4. `MASKED-IDENTICAL`：npp **`tables=104 compared=75`**、node **`tables=116 compared=87`**，`diffRows=0 maskedRows=0 unmaskedRows=0 lenDiff=0`，只套 **7 组既有掩码**。
5. 先 `RECORD=1` 再 gate：DB **643/0/0/30**、SM **1225/0/0/4**，两套 **`new=0 gone=0`**。
- **附加**：四腿 `fallbackWarnings=0`；`orphanNull=0 leaked=0 k1Unmapped=0`；NULL 配对 npp `FROM 1/1`、`TO 2/2`，node `FROM 1/1`、`TO 8/8`；负键表 `in-list: both-legs`、`in-mask-scope: yes`、掩码行 `diffRows=0`。

### 五、`SM` 例数归因（`+15`）

本轮 `1225`，上一锚点 `1210`，差 **`+15`**——正是 **PR #78 新增的 `ReferenceNativeRowWiringTest` 15 个 `@Test`**。不是漂移、不是过滤漏跑。

### 六、B6/B7 仍内核路径

`nativeDecodes=1701`、`javaDecodes=0`、`TOTAL rowWrites=1718 rowDeletes=5113`——写/删经内核行路径，未退回 Java 腿。

### 七、落点

1. 本条（`DA236`）。
2. `design/l2-slice-references-design.md`：文首状态改全片关账、§4.1 `M3` 行改「已关账」；新增 `§4.5.1`「`M3` 结果」表。
3. `STAGE-INDEX.md`：`LS-7` 三处行（§2 编号、§4 第 6 行、§4.1 详情）改 `M0`–`M3` 全关账。
4. `decision-log.md`：索引加 `DA236` 行；收号自检改「最大正式号 `DA236`、首个可用 `DA237`」。

---

## DA-待发号（LS-2 收口单：DA206 条件解除）`NativeCodeRowCodecTest#rollbackUndoRedoStayReadableThroughBothPaths` 已转绿、LS-2 存储层交付无条件成立（2026-12-23）

**日期**：2026-12-23　**基线**：`029fb9cf1e2c69f8ca702a0fa66e5f9b6db9eb5c`（`master`）
**状态**：`DA206` 的 **`LS-2` 带条件收口已解除**（仅限该条条件）；`LS-2` **不宣称关片**——`DA225` 重归属 17 条 + B3 `K04` 写侧影子 10 条仍在片账上（§六）。
本单 **docs-only**：不改产品 Java/Rust、不改 ABI、不改 `.gbf` 布局、不改任何开关默认、不跑构建与 CI。
**编号**：**未发号**。收号自检（2026-12-23，`029fb9cf`）：`decision-log*.md` 内最大正式号为 `DA236`（2026-12-23 `LS-7` `M3` 关账），首个可用号为 `DA237`（`decision-log.md:239`）。本单不占用号段，建议后续台账单按 **`DA237`** 发号；发号权留台账单。

### 一、DA206 的解除条件（原文逐条）

`DA206` 正文见 `decision-log-da153-slices.md:932-955`；条件在 §四（`:949-952`）：

| # | 条件原文 | 性质 |
|---|---|---|
| C1 | 「该用例**转绿**」 | 主路径 |
| C2 | 「或明确**降级**并给出理由且**经用户确认**」 | 备选路径 |
| C3 | 「在上述任一条件达成前，该条目排入 `LS-2b` / 后续 lane 处理，不计入已交付」 | 未达成时的临时处置 |

另有一条**回填**（`:954-955`，2026-12-20）：条件已随 `DA220` 满足，但「本条正文不改」，正式解除仍归 `LS-2` 收口单。本条即该收口单。

### 二、逐条核对（只认实测，不用推断补）

**C1「该用例转绿」：有据（逐例 JUnit XML + 当前基线 skip 名单 + 代码/修复来源三层证据）**

| 证据 | 位置 | 读数 |
|---|---|---|
| 逐例 JUnit XML | GitHub Actions run `50551039309` artifact `17335865932`（`db46-batch6-native2-junit-xml`）→ `db/TEST-db.NativeCodeRowCodecTest.xml` 的 `testsuite` 行 | `tests=15 failures=0 errors=0 skipped=0`；`testcase name="rollbackUndoRedoStayReadableThroughBothPaths"` **PASS**（无 `failure`/`skipped` 子节点） |
| 同轮全量汇总（核对 `DA220` 读数） | 同一 artifact 内 53 个 `db/TEST-*.xml` 求和 | DB **`641/0/0/30`**；artifact 另含 SoftwareModeling 目录，合计 `1837/0/0/33`（= 641+1196 / 0 / 30+3），与 `DA220:1538` 的 `641/0/0/30`、`1196/0/0/3` 一致 |
| 当前基线（2026-12-23） | run `51204098689` artifact `17610977908`（`ls7-m3-nondegradation-evidence`）→ `evidence/20261223-m3/nondegradation-observed.json` 的 `db` 段 | `tests=643 failures=0 errors=0 skipped=30`、`failureSet=[]`；`skippedSet` 30 条**逐条列举**，**不含** `NativeCodeRowCodecTest#rollbackUndoRedoStayReadableThroughBothPaths` ⇒ 该轮它是「跑过且未失败」，不是被 skip |
| 当前基线的门禁读数 | 同 artifact `nondeg/gate.out` | `observed db: tests=643 failures=0 errors=0 skipped=30`、`sm: tests=1225 ... skipped=4`；`RESULT: PASS` |
| 代码（用例本体） | `Ghidra/Framework/DB/src/test/java/db/NativeCodeRowCodecTest.java:195-273` | 建五张 code 表、写行、`endTransaction(false)` 后 `undo()`/`redo()`，同时校验行本体与投影（`:235-236` 断言 `NativeCodeView.get()` 非空、`:267-268` 断言 `encodes()>0`/`decodes()>0`） |
| 代码（前提修复） | 同文件 `:81-97`（`@Before`/`@After`） | `@Before` **同时**置 `CODEC_SWITCH` 与 `CODE_SWITCH` 为 `true` 并成对还原；注释 `:86-89` 明写「codec 开关单独不够：`NativeCodeView.get()` 由投影开关门控（默认 false）」并标注 `DA206 / DB46 step 1` |
| 修复来源 | `decision-log-da153-slices.md:1561`（`DA220` 批次表第 1 行，PR #14 `f66379a6`） | 「同批修 `NativeCodeRowCodecTest` 的 `@Before` 双开关（DA206/G10）」，DB 失败 `46→30` |
| 同一代码面 | `a8edd389`（run `51204098689` 的 head）与本基线同 blob：GitHub contents API 返回 `1d354565e3dd86dca3cba46617a342c736879d10`，与 `git hash-object` 本地值相同 | 当前证据轮与基线 `029fb9cf` 的该测试文件**逐字节相同**，读数可直接落到本基线 |

**C2「降级 + 用户确认」：未采用。** 查不到任何「降级该用例」的用户确认记录（`docs/` 全文无对应条目）；因 C1 已成立，C2 无需启用。

**C3「未达成前排 `LS-2b` / 后续 lane」：前提已消失。** 查不到该用例被排入 `LS-2b` 的登记（`LS-2b` 已于 2026-12-12 M3 收口，`STAGE-INDEX.md:203`）；C1 成立后该临时处置不再适用。

### 三、根因订正（不改 `DA206` 正文，只在此留痕）

- `DA206` §一（`:937`）把失败面描述为「**code 表行路径 + 事务回滚/撤销重做**」。实测修复点落在**测试前提**：投影开关默认 `false` 使 `NativeCodeView.get()` 返回 `null`，用例在 `:235-236` 就失败，根本走不到行路径断言。故该失败**不是 `LS-2` 存储层缺陷**，而是**测试前提缺陷**；该用例的修复只改测试 `@Before`（`db46-batch1-fix/REPORT.md:5` 的「只改测试」指该测试修正交付；同批 PR #14 另含产品侧 `0x35`/`0x7x` 门控，`DA220:1561`）。
- 结论按 C1「转绿」成立；`DA206` 正文与 `DA220` 正文均**不改**，本条只补订正注。

### 四、`DA220` 引用的出处订正（不改 `DA220` 正文）

- `DA220:1538` 写「CI native 全量 run `50551039309`，head `861bbfcc`」。实查 GitHub API：该 run 的 `head_sha` 是 **`40bbf21904cced62aa42992e5981950cbe4ba056`**（提交时间 2026-12-19T23:00:19Z，run 创建 23:00:23Z，artifact 内 XML 时间戳 23:13）；而 `861bbfcc` 提交于 **23:33:41Z**（父 `c4ec569a`），晚于该 run 完成，**不可能是它的 head**。基线 `d0665be6`（23:45:21Z，PR #20 合并）同样晚于该 run。
- **读数本身仍成立**：artifact 求和为 `641/0/0/30` + `1196/0/0/3`，与 `DA220` 一致；只是「head `861bbfcc` / `d0665be6` 口径」的表述不准确。建议由后续台账单订正 `DA220` 的 provenance，本单不动其正文。

### 五、裁定：解除范围与「解除后 LS-2 的操作面变化」

**解除范围（严格限缩）**

1. 仅解除 `DA206` 的**那一条**条件：`NativeCodeRowCodecTest#rollbackUndoRedoStayReadableThroughBothPaths` 属 `LS-2` 范围且已转绿。
2. `LS-2` 收口状态由「**带条件**」改为「**条件已解除：存储层交付成立**」。
3. `DA205`「46 条均不阻塞」对该条的回滚（`DA206:941`）**随解除失效**；其余 45 条的归属与处置不变（`DA206:946`）。

**操作面变化（能宣称 / 不能宣称）**

| 面 | 变化 |
|---|---|
| 可宣称 | `LS-2` 存储层交付（五表行编解码、只读投影、归并消费）**无条件成立**；native 口径 `:DB:test` 失败集为空（`643/0/0/30`，2026-12-23 run `51204098689`） |
| **不可宣称** | ①「`LS-2` 全片完成/关片」；②「`LS-2` 无剩余工作」；③「`DA225` 的 27 条已处理」——17 条重归属/待接 + 10 条写侧影子仍在本片账上（§六），只重归属、未排期、未改本片判据（`DA225:1993`、`:2065-2067`） |
| 回归口径 | **不变**：G6 护栏 + 两语料 `-noanalysis` 判据 + 非退化（当前锚点 DB `643/0/0/30`、SM `1225/0/0/4`，`DA236` §四判据 5）；本单不新增判据 |
| ABI / `.gbf` / 开关 | **零变化**：`GN_ABI_VERSION` 仍 `0x0001_0006`；不改 `.gbf` 布局；不改任何开关默认（含 `nativeL2IndexRow` / `nativeCodeRowCodec` 现为 `true`，不因本单变动） |
| `LS-2b` / `LS-10` | 不受影响：`LS-2b` 已 M3 收口；`LS-10` 并入 `LS-2` 后续扩展的裁定（`DA221`）不变 |

### 六、17 条重归属/待接 + 10 条写侧影子的收口路径（本轮不执行）

**口径**：27 条全部是「内核边界之外的停留项」或「待接前置」，**不是缺陷**（`DA225:1992`）；逐条原因见 `evidence/rust-core/c2/C2-B4/REPORT.md:115-137`（B4）与 `C2-B3/REPORT.md:12-32`（B3）。以下为**分类 + 每条处理方式 + 必须另立的单**。

#### 6.1 十二件「地址空间 / overlay 模型」（`LS-2` 重归属）

| # | B4 行号（`C2-B4/REPORT.md:120-133`） | 当前树行号 | 方法 / 判定 | 处理方式 |
|---:|---:|---:|---|---|
| 1 | 1401 | `MemoryMapDBBase.java:1410` | `createInitializedBlockBody`，`overlay && !isOverlaySpace()` | 留壳（Java Program 模型） |
| 2 | 1418 | `:1427` | 同上，`createdOverlaySpace`（回滚删 overlay 空间） | 留壳；回滚语义在 Java |
| 3 | 1442 | `:1451` | `createInitializedBlockBody(FileBytes…)`，同 overlay 分支 | 留壳 |
| 4 | 1492 | `:1501` | `createUninitializedBlockBody`，同分支 | 留壳 |
| 5 | 1522 | `:1531` | `createBitMappedBlockBody`，同分支 | 留壳 |
| 6 | 1563 | `:1572` | `createByteMappedBlockBody`，同分支 | 留壳 |
| 7 | 1650 | `:1659` | `moveBlockBody`，`block.isOverlay() && isNonLoadedMemoryAddress()` | 留壳 |
| 8 | 2766 | `:2766` | `removeBlockBody`，`OverlayAddressSpace` 生命周期 | 留壳 |
| 9 | 2792 | `:2792` | `checkRange`，`!space.isMemorySpace()` | 留壳（地址空间身份） |
| 10 | 2797 | `:2797` | `checkRange`，空间身份比较 | 留壳 |
| 11 | 2805 | `:2805` | `checkRange`，默认空间解析 | 留壳 |
| 12 | 2807 | `:2807` | `checkRange`，image base 跨越 | 留壳（image base 是 `AddressMapDB` 的 Java 事实） |

- **行号口径**：B4 表的前 7 条与当前树差 **+9 行**（文件上部新增 9 行），第 8–12 条未漂移；**以方法名 + 判定为准**，行号仅作定位。
- **处理方式（12 条同一张单）**：立 **1 张「`LS-2` 内存边界裁定单」**，默认选项 = **永久留壳**（内核只管字节与结构行，不建地址空间/overlay 模型），逐条在 `design/l2-slice-code.md` 边界清单登记「不迁 + 理由 + 行锚点」；选项 B「扩内核地址空间模型」需新 ABI 与新判据，**不建议**，且必须 owner 裁定。
- **验收**：12 条每条有归属与理由；C2 账上不再挂这 12 条（`Ratchet` 只记 `stale` 去向，不刷新基线）；`LS-2` 判据不变。
- **必须另立单**：是（上述 1 张）。

#### 6.2 三件 mapped 反查（`LS-2` 待接）

| # | B4 行号 | 当前树行号 | 方法 / 判定 |
|---:|---:|---:|---|
| 13 | 2842 | `:2844` | `getMappedIntersection`，结果对象是 Java `AddressSet` |
| 14 | 2874 | `:2870/2881` | `getMappedRange`，`isBitMapped` 分支 |
| 15 | 2888 | `:2888` 附近 | `getMappedRange`，`start == null || start > end` 边界 |

- **前置必须先复核，不能沿用旧表述**：`DA225:1993`/`:2021` 与 `C2-B4/REPORT.md:166-168` 写「产品侧从未调用 `gn_mem_mapped_register`（内核只有 `gn_mem_mapped_unmap`）」。当前树事实相反：
  - `gn_mem_mapped_register` **已导出**：`native/ghidra-native/include/ghidra_native_db.h:2739`；实现 `native/ghidra-native/src/db/mem_mapped.rs:544`；
  - Java 侧绑定仍在：`Ghidra/Framework/DB/src/main/java/db/NativeMemoryView.java:940`，封装 `setMappedSubs` 在 `:1368`（**零调用点**）；
  - **C2h 起内核在镜像提交时自派生 mapped 记录**：`native/ghidra-native/src/db/ffi_mem.rs:955`（`derive_mapped_records`）、`:1077`、`:1239`；`MemoryBlockDB` 的 `pushNativeFileBytesChains`/`pushNativeMappedSubs` 已删除（`STAGE-INDEX.md:346`，DA193）。
- **处理方式**：立 **1 张「mapped 反查对拍单」**——先用既有 `gn_mem_mapped_unmap`（`ghidra_native_db.h:2757`）对 `getMappedRange`/`getMappedIntersection` 做 A/B 对拍（含 bit-mapped 与 byte-mapped、`skip_back` 两值、源区间越界）；对拍通过则接线，不通过则留 Java 并把失败形态写进片设计。**禁止**以「产品未调 register」作为阻塞理由——该前置已被 DA193 取代。
- **必须另立单**：是（1 张；对拍 + 接线/留 Java 的裁定）。

#### 6.3 两件 Code 域指令冲突判定（`LS-2` Code 域）

| # | B4 行号 | 当前树行号 | 方法 / 判定 |
|---:|---:|---:|---|
| 16 | 3121 | `:3123-3125` | `checkRangeForInstructions`，`CodeManager.getInstructionContaining(start,true)` |
| 17 | 3124 | `:3130-3131` | 同方法，`getInstructionAfter(start)` |

- **处理方式**：立 **1 张「`LS-2` code 域指令冲突判定单」**。默认选项 = **留 Java**（`CodeManager` 依赖 `InstructionDB` 与指令语义，且 code 片已按 `DA123` 修订范围收口，`DA126` §三列了三条限制）；选项 B = 内核提供「区间→指令」索引（需新 ABI 与新判据，不建议）。
- **必须另立单**：是（1 张）。

#### 6.4 十件写侧影子（B3 `K04`，`LS-2` 批准边界）

| # | 组成 | 代码点（当前树） | 处理方式 |
|---:|---|---|---|
| 18–19 | `fileBytesModified` **2 条** | `FileBytesAdapter.java:156-158`（转 `MemoryMapDBBase.java:289`）；调用方 `FileBytes.java:301`、`:370` | 留 Java：内核写完后由 Java 重建影子并标脏 |
| 20–27 | `refreshFileBytesAfterNativeWrite` **8 条** | 抽象 `FileBytesAdapter.java:172`；实现 `FileBytesAdapterV0.java:155`；调用 `MemoryBlockDBBase.java:1021`；定义 `MemoryMapDBBase.java:309`；无表实现 `FileBytesAdapterNoTable.java:57` | 留 Java；写后影子重建的时机/次数/参数**一字未动**（`C2-B3/REPORT.md:29-32`） |

- **逐条行号查不到**：`K04` 的 10 条清单在 `c2-232/clusters/K04.tsv`，该文件**未入库**（仓库内无 `docs/**/c2-232/clusters/`，`C2-B3/REPORT.md:5/14` 只给 `2+8` 计数）。故只能给「2+8 组成 + 上述代码点」，**不编号凑数**。
- **处理方式**：立 **1 张「`FileBytes` 影子写侧单」**，范围 = 影子链的**节点表持有 + 回滚/变更通知契约**；前置 = `DA207` 的 W3a/W3b（`FileBytesAdapterV0.deleteFileBytes` 只删行、不释放缓冲，`:163-171`；W3b 未启动）。默认方案 = **影子链留 Java，内核只写行**，需 owner 签字接受；若选下沉，必须先定义「写失败影子停在旧节点表、写成功与内核落盘一致」的判据。
- **必须另立单**：是（1 张）。

#### 6.5 另立单汇总（4 张，均不在本轮）

| 单 | 覆盖 | 类型 |
|---|---|---|
| ① `LS-2` 内存边界裁定单 | 6.1 的 12 条 | 裁定（默认留壳）+ 边界清单落字 |
| ② mapped 反查对拍单 | 6.2 的 3 条 | 执行（先对拍、再接线或留 Java） |
| ③ `LS-2` code 域指令冲突判定单 | 6.3 的 2 条 | 裁定（默认留 Java） |
| ④ `FileBytes` 影子写侧单 | 6.4 的 10 条 | 执行/裁定（先 W3b 闸门） |

> 不建议按 27 条拆 27 张单：四组的判定机理各自同源，拆细只会把同一裁定重复 12/8 次。

### 七、落点

| 文件 | 改动 |
|---|---|
| `docs/programdb/decision-log-da153-slices.md` | 本条 |
| `docs/programdb/decision-log.md` | 索引加「`DA-待发号`（`LS-2` 收口单：`DA206` 条件解除）」一行；**不推进**「首个可用号」（仍 `DA237`） |
| `docs/programdb/STAGE-INDEX.md` | §4.1 `LS-2` 行末尾追加「**`DA206` 条件已解除（2026-12-23，`DA-待发号`）**：逐例 JUnit XML PASS、当前基线 `643/0/0/30`；`LS-2` 仍不关片（27 条另单）」 |
| `docs/programdb/design/l2-slice-code.md` | 新增 §8「收口状态」：条件解除结论、证据指针、27 条收口路径指向本条 §六 |

### 八、未决

1. 四张另立单的排期与 owner（本单只给路径，不排期）。
2. `DA220` 的 provenance 表述（head `861bbfcc`）是否由台账单订正。
3. `LS-2` 片级关片条件：是否以「27 条全部有归属 + 四张单至少 ①③ 裁定完成」为闸门，需 owner 裁定。

---

## DA-待发号（LS-3 片级关账）符号域 `SymbolTable` / `SymbolManager`：片内无工作属实，补关账落字（2026-12-23）

**日期**：2026-12-23　**基线**：`029fb9cf1e2c69f8ca702a0fa66e5f9b6db9eb5c`（`master`）
**状态**：`LS-3` **片级关账**（`M1`/`M2`/`M3` 均有记录、片内无未完成工作）。本单 **docs-only**：不改代码/ABI/`.gbf` 布局/开关默认、不跑构建与 CI；不改历史 DA 正文。
**编号**：**未发号**。收号自检（2026-12-23，`029fb9cf`）：最大正式号 `DA236`，首个可用 `DA237`（`decision-log.md:239`）。本单不占号，建议台账单按 **`DA238`** 发号（与 `LS-2` 收口单 `DA237` 相邻）；发号权留台账单。

### 一、盘点核对（「片内已无工作」是否属实）

| 事实 | 证据 |
|---|---|
| 立案：符号域为 `LS-3`，范围六表 + 四个 manager | `decision-log-da064-091-l2-definition.md:491-535`，立案段 `:517-527` |
| `M1`/`M2` 完成：消费者清单 1,201,477 次、稀疏列/缓存/历史写入点、跨引擎读回与写后读回 | `design/l2-slice-symbol-design.md:61-89`；`DA82`（`decision-log-da064-091-l2-definition.md:539-568`） |
| `M3` 债务记账完成，结论「不再有片内工作」 | `DA111`（`decision-log-da092-119-code-merge.md:1125-1136`），原文见 `:1131` |
| `§8` 待勘定六项全部回答 | `design/l2-slice-symbol-design.md:132-141`（第 0 项 `:134`、第 1–6 项 `:135-141`） |
| `T2` 三笔前置均已单独收口 | `C2-b`「视为满足」：`DA129`（`decision-log-da120-152-slices.md:374-378`）；原生索引 Phase 1–4：`DA129`–`DA152`、翻默认 `DA158`（`decision-log-da120-152-slices.md:1246`）；`UC-C5` 写侧随 Phase 3；`DA166` 明写「T2 后续已全部闭合」（`decision-log-da120-152-slices.md:1478`） |
| 片内无未完成任务（再次确认） | `DA166`：`decision-log-da120-152-slices.md:1477`（「片内不再有工作」） |

**结论：属实。** `M1`（证据收口）、`M2`（写语义/口径）、`M3`（债务记账）都有记录，剩余事项均已被单独单吸收或明确挂在阶段 B，不是片内工作。

### 二、退出判据五条与证据（`design/l2-slice-symbol-design.md:102-115`）

| # | 判据 | 证据（实测） | 判定 |
|---|---|---|---|
| 1 | D7 trace 在 `Symbols`/`Label History` 上确定性、两引擎逐字节相同 | `design/l2-slice-symbol-design.md:296-310`（§9.9）：`Symbols` 11,487 行两腿同一 `fnv=655ed9c8e4bb3fe9`；`Label History` 11,502 行 `361edc942f37ea37`（排除 `User`/`Date`）；证据 `docs/programdb/evidence/l1-mem/20261208-symbol-trace/{README.md,run-off.txt,run-on.txt}` | ✔（表述有瑕疵，见 §四-3） |
| 2 | 记录级差分 JUnit 全绿，含删除不复用键号、迭代器失效、回滚后可复用键号三条 | `Ghidra/Framework/DB/src/test/java/db/TableKeyPolicyDifferentialTest.java:29-43`（D2/D5/D6 三问逐条写明）、`:98-99`（唯一 `@Test`）；回滚侧 `Ghidra/Features/Base/src/test/java/ghidra/program/model/symbol/SymbolTransactionRollbackTest.java:28-45`（两例：单事务回滚、嵌套事务延迟回滚） | ✔（证据是**表级差分 + 符号回滚**，片设计未挂接；本次回填指针，见 §五） |
| 3 | 两引擎存盘文件互相读回相等 | `docs/programdb/evidence/l1-mem/20261208-symbol-xread/analysis.md:24-38`：`Symbols` 五次观测同 `11484 / cf857e6e0f3ff0ed / ad6b9c7ab1379089`；`Label History` 同库内一致、跨库仅 `Date`/`User` 不同（`:40-49` 判读） | ✔ |
| 4 | 无 JVM 读 `Symbols`/`Label History` 与 Java oracle 逐字节相同 | 同文件 `:29`、`:36`（`dbdump` 与 Java 同摘要）；方法学限制 `:51-60` | ✔ |
| 5 | `:SoftwareModeling:test` 与 `:DB:test` 非退化 | 判据行原记旧基线 `1077/3/3`、`494/0/10`（`design:109`，已过期）；**当前实测**：run `51204098689` artifact `17610977908` → `evidence/20261223-m3/nondegradation-observed.json`：DB `643/0/0/30`、SM `1225/0/0/4`，`failureSet=[]`、`new=0 gone=0`；`nondeg/gate.out` 判定 PASS | ✔（旧基线作历史） |

### 三、裁定

1. **`LS-3` 片级关账**：`M1`/`M2`/`M3` 均有记录，片内无未完成工作（§一）；五条退出判据均有可指认证据（§二）。
2. **不宣称**：①「契约 §10 已有 `LS-3` 条款」——**没有**（见 §四-1）；②「`T2` 三笔由本片完成」——它们各自单独收口；③「判据 2 是符号域专用测试」——实际是表级差分 + 符号回滚，见 §四-4。
3. **不改**任何历史 DA 正文；`LS-3` 的 `T2` 阶段条目（`DA129`–`DA152`、`DA158`）保持原状。

### 四、如实列出的「非片内但未清」项（不计入关账，不得当作已完成）

1. **契约 §10 无 `LS-3` 条款**：`STAGE-INDEX.md:63`、`:286` 均记「`LS-3` 仍缺」；`rust-core-boundary-contract.md` §10 现有 §10.1–§10.9 无 `LS-3`。按 §10 门槛原文（`contract:246-247`「L2 切片**若要动内核侧**，必须在此登记该片对内核的接口义务」），`LS-3` 未新增内核侧义务（行本来已由内核服务，`M2` 不新增写 FFI，`design:75`），故**不构成义务缺口**；但是否补写条款属 **DA64 切片评审**的裁定，本单不改该表述、也不自造条款。
2. **`DA166` 两条登记残余：一条已被后续修复消解、一条仍在**（`DA166` 原文 `decision-log-da120-152-slices.md:1479`，正文不改）：
   - ① `releaseNativeHandles()`：`DA166` 记「全仓零调用点」，**在当前基线已不成立**——`Ghidra/Framework/DB/src/main/java/db/Table.java:220-228`（R3 修复 `releaseNativeIndexHandles`）已调用 `indexTable.releaseNativeHandles()`；定义在 `IndexTable.java:183`、`FieldIndexTable.java:392`。该项按「已接上」记，不再列为残余。
   - ② `prime()`：定义仍在 `NativeIndexFieldIterator.java:398`、`NativePrimaryKeyIterator.java:163`，全仓 `prime(` 仅这两处定义、**零调用**；`FieldIndexTable` 三构造点已不调用（`DA155`「no eager prime」）。仍为登记残余，另行排期。
   两项均**不是符号域功能缺口**，不并入本关账单。
3. **判据 1 的「116 行级别」表述**（`design:104`）与实测形态不符：实际是全表摘要（`Symbols` 11,487 行、`Label History` 11,502 行）。本次只加订正注（§五），不改判据语义。
4. **判据 2 的证据挂接缺口**：`TableKeyPolicyDifferentialTest`（D2/D5/D6）与 `SymbolTransactionRollbackTest` 未被片设计引用；本次在 §5 回填指针，**不新造测试**，也不把表级证据冒充符号域专用证据。
5. **片设计头与台账状态陈旧（订正前）**：`design/l2-slice-symbol-design.md:5` 原写「状态：提案。`M1` 未开工」；`STAGE-INDEX.md:48` 原写「提案」；`contract:181` 的 `LS-3` 行原停在「`M3` 只剩债务记账」。本次随关账落字订正。

### 五、落点

| 文件 | 改动 |
|---|---|
| `docs/programdb/decision-log-da153-slices.md` | 本条 |
| `docs/programdb/design/l2-slice-symbol-design.md` | 文首状态改「**已关账（2026-12-23，`DA-待发号`）**」；§4 末尾加关账指针；§5 末尾加证据挂接块 + 「116 行级别」订正注 |
| `docs/programdb/STAGE-INDEX.md` | §2 `LS-3` 行（`:48`）与 §4.1 `LS-3` 行（`:204`）状态改「片级关账（`M1`/`M2`：DA82；`M3`：DA111；关账 2026-12-23 `DA-待发号`）」；`:63` 中「`LS-1`/`LS-3` 仍缺」的 `LS-1` 部分订正为已由 `DA176`（§10.6）补齐、`LS-3` 仍缺（原样保留 `LS-3` 事实） |
| `docs/programdb/rust-core-boundary-contract.md` | §5 `LS-3` 行（`:181`）状态追加「片级关账（2026-12-23，`DA-待发号`）」；§10 不加条款 |
| `docs/programdb/decision-log.md` | 索引加「`DA-待发号`（`LS-3` 片级关账）」一行；**不推进**「首个可用号」（仍 `DA237`，建议号 `DA238`） |

### 六、未决

1. 契约 §10 是否补 `LS-3` 条款（DA64 切片评审；本单不加）。
2. `DA166` 两条登记残余的排期（`prime()` 清理；`releaseNativeHandles` 已接调用点，只需复核覆盖）。
3. 判据 2 是否需要符号域专用差分单（建议不需要：`TableKeyPolicyDifferentialTest` 已覆盖 D2/D5/D6，符号域另有 `SymbolTransactionRollbackTest`）。

---

## `DA-待发号`（`LS-5d` 准入补口径 + 立项）：第二语料 `node.exe`、判据转正、§10.9 定稿、`saveAs` 改每腿落盘（2026-12-23）

**日期**：2026-12-23　**基线**：`2dca27087c9ec5c10509ed37a06e5459465e8609`（`master`）
**状态**：`LS-5d` **已立项**（`DA-待发号`）；`M1` **未开工**（进入判据 ①⑤ 仍未闭）。本单 **docs-only**：不改产品代码/ABI/`.gbf` 布局/开关默认，不建 `docs/programdb/tools/ls5d-m1/`、不跑 CI。
**编号**：**未发号**。收号自检（2026-12-23，`2dca2708`）：最大正式号 `DA236`（`LS-7` `M3` 关账单），首个可用 `DA237`；`DA237`/`DA238` 已被两张未发号单建议占用，本单建议 **`DA239`**；发号权留台账单。

### 一、七条口径（照 owner 定）

| # | 口径 | 落点 |
|---:|---|---|
| 1 | **第二语料 = `node.exe`**（沿用 DA226 pin：v22.24.0 win-x64，exe 87,428,936 B / `f691be79…ca825`）；`M1` **首步先实测**其对四表的存在性与 `rows`，不足**如实记缺口**，不得用 npp 单语料外推，也不得把「npp + 构造负载两腿」当两语料；构造负载只承担行等价与空形状 | 片设计 §2.5、§4.2 `C1`/`C3`、§5.2 风险 9、§5.3 停车 7、§5.5 第 1 项、§7.2 第 6 步；契约 §10.9 停车 7 |
| 2 | **`saveAs` 处置**：按 `LS-6` 已裁偏差 1 走——每腿独立工程副本 + 可写趟由 headless 趟末落盘，**不用 `DBHandle.saveAs`**；理由 `-process` 级读腿打不开独立 `.gbf`（脚本内 `save()` 与 headless 事务锁冲突） | 片设计 §4.2 `C3`、§4.3；契约 §10.9 证据 1 |
| 3 | **读入口**：按本片 §3 读路径现盘，逐项给入口名/返回序列字段/代码行号；**只列 4 个、缺口 1**，不凑数 | 片设计新增 §3.6；§4.1 `M1` 行 |
| 4 | **判据转正**：去掉「草案，不作开工授权」；六条各给判定式与分母口径（`ABSENT` 不折 0、独立布尔 `C1`–`C6`、四层 digest） | 片设计 §4.2 |
| 5 | **契约 §10.9 定稿（2026-12-23）**，兑现「`M1` 开工前定稿」 | 契约 §10.9 标题/状态 |
| 6 | **G6 两处硬伤**：`TableRawDigest` 参数按仓内 `storedkeys` token（无 `-StoredKeys`）；`AssociationID` 多重集写成可执行判定（排序后逐元素相等，比较字段 `AssociationID` 64 位原值，排序键无符号 64 位升序） | 片设计 §4.2 `C2`；契约 §10.9 证据 3 |
| 7 | **立项与发号**：本片立项，文中一律 `DA-待发号`；建议号见上；发号权归台账单 | 本条、片设计文首与 §7.2、契约状态行、`STAGE-INDEX` §2/§4.1 |

### 二、逐项事实（只读核对）

| 事实 | 证据 |
|---|---|
| `TableRawDigest` 无 `-StoredKeys`；实参是 `storedkeys`/`keys<n>` 位置 token，表参数是主表名，`#0` 由 `getIndexedColumns()` 派生 | `Ghidra/Framework/DB/ghidra_scripts/TableRawDigest.java:169-190`、`:214-221`、`:239-240`；`ABSENT` 见 `:210` |
| 本片 §3.1–§3.4 只有 4 个 Table 级只读入口（`findRecords`/`getRecord(long)`/`iterator()`/`indexIterator`）；`indexKeyIterator` 属区间删、名表 map 不触表、`dbdump` 是 oracle | `SettingsDBAdapterV1.java:109-112`、`:242-244`、`:297-300`、`:302-307`、`:309-317`、`:171-185`、`:232-239`；`Table.java:2329`、`:1256`、`:2742`、`:2476` |
| `saveAs` 偏差已是 `LS-6` 裁定事实（非本单新造） | `decision-log-da153-slices.md:2572-2575`（`DA230` §六 偏差 1）；`tools/ls6-m3/README.md:105` |
| 非退化锚点已前进，不得写死 641/1196 | `design/l2-slice-references-design.md:278`（DB 643/0/0/30、SM 1225/0/0/4） |
| 发号现状 | `decision-log.md:239`（最大 `DA236`、首个可用 `DA237`；两张未发号单建议 `DA237`/`DA238`） |

### 三、`M1` 开工前还差几步（不宣布开工）

1. ① 闭：本片立目四表两语料 digest 对 + 两张 `#0` 在 LS-4 `M1` 之后复跑（片设计 §2.5 第 1 步）。
2. `node.exe` 四表覆盖实测（存在性、`rows`），不足记缺口并停（§2.5 第 2 步、§5.3 第 7 条）。
3. 开关骨架落代码（`ghidra.db.nativeSettingsRowCodec.enabled`，默认 `false`、零产品调用点、单测）另单（§2.5 第 3 步）。
4. 非退化锚点动工前复跑重钉（§2.5 第 4 步）。

判据转正与 §10.9 定稿已由本单完成，不在这四步内。**①⑤ 未闭 ⇒ 不宣布开工**。

### 四、未决 / 残余

1. `node.exe` 对四表覆盖**未测**（本轮沙箱无 JDK/`dbdump`，且覆盖本身是 `M1` 首步）。
2. 第 5 个读入口若 `M1` 确有需要，须由 owner 先落设计（本单不凑数、不在工具内自加）。
3. 同一 `-StoredKeys` 写法亦见 `design/l2-slice-references-design.md:330`（`LS-7` 已关账文档），**本单不改**，如需订正另单。
4. 开关骨架、`M1` 取证工具、构造负载脚本均未建（本单 docs-only）。

### 五、落点

| 文件 | 改动 |
|---|---|
| `docs/programdb/design/l2-slice-datatype-settings-design.md` | 文首状态/依据；§1.1 第二语料注；§2.1 ④⑤ 与本单结论；新增 §2.5；新增 §3.6；§4.1 `M1` 行；§4.2 转正 + 判定式；§4.3 目录/落盘；§5.2 风险 9；§5.3 停车 7；§5.5 第 1 项；§7.1/§7.2 |
| `docs/programdb/rust-core-boundary-contract.md` | §10.9 草案 → 定稿（2026-12-23）；证据 1（`saveAs` → 每腿落盘）、证据 3（`storedkeys` + 多重集可执行判定）；停车 7 |
| `docs/programdb/STAGE-INDEX.md` | §2 `LS-5` 行、§4.1 `LS-5d` 行、§4.1 更新块 |
| `docs/programdb/decision-log-da153-slices.md` | 本条 |
| `docs/programdb/decision-log.md` | 索引行；未发号条目段 9 → 10 条 |

---

## DA-待发号 `LS-5d` ⑤ 闭（`node.exe` 四表覆盖 + 跨进程归一化口径 + `4193` 订正）（2026-12-24）

**日期**：2026-12-24　**基线**：`8c853b725b4b4b7ac96f083a2b4d89dd9a2cc76f`（`master`，S0 已合）
**状态**：`LS-5d` 判据 ⑤ **已闭**；① **仍未闭**、`M1` 未开工。本单 **docs-only**，不改产品代码/ABI/`.gbf` 布局/开关默认。
**编号**：全文写 `DA-待发号`（发号权留给后续台账单）。收号自检（2026-12-24，`8c853b72`）：最大正式号 `DA236`；**建议号 `DA240`**——`DA237`/`DA238`/`DA239` 已被三张未发号单占用；与 `decision-log.md:241` 一致。

### 一、⑤ 闭的判据与读数

判据改为「**两语料覆盖 + 同库两腿 digest + 跨进程归一化**」，不再要求两次独立导入逐字节相同。证据 run `51366546326`、artifact `ls5d-coverage-normalized-evidence`；`.so` `a0e35f15…0ba8`、`DB.jar` `6b68b205…608b`。

- `node.exe` 四表 + `Data` 覆盖通过：`Default Settings` **2** / `Default Settings Names` **1** / `Instance Settings` **122,626** / `Instance Settings Names` **1** / `Data` **707,041**；两张 `#0` 均 **PRESENT** 且行数与主表一致。
- 同库两腿 digest 全部 MATCH（主表 4 张、索引 2 张）；两次 `dbdump --verify` **exit 0 `RESULT: PASS`**。
- 口径落点：片设计 `docs/programdb/design/l2-slice-datatype-settings-design.md:160`（⑤ 行）、`:204`（§2.5 第 2 步）、`:211`（§2.5 2026-12-24 补）、`:292`（§4.2 跨进程口径）、`:21`（文首状态）。

### 二、归一化自洽（npp）

两次导入按 `AssociationID` 排序后 **22,254 行逐元组相同**；结构字段与另三表原始行亦相同。

### 三、两条机制事实（单列）

1. **跨进程导入不是逐字节可复现的**，根因不是随机 `UnID`：差异只在 `Instance Settings` 的 col0 `AssociationID`（`LongField` 8 字节），三次导入的**取值集合完全相同**（22,254 个，min/max 一致），变化的是 `SettingsID`（行键）与 `AssociationID` 的**配对顺序**，即分析期创建记录的先后不确定；`key=0` 三次恒定，col1–col3 与其余三表 **0 行差异**。
2. **因此「两次独立导入必须逐字节相同」不能作为判据**，须改为按 `AssociationID` 排序后的归一化元组比较。`LS-6` 那次是真随机 `UnID`（`LS6M2-RET`），与本次的插入顺序**不同型**，两者别混为一谈。

### 四、node 成本

- 落盘 **688,013,312 B**，sha `54b5eaa8…1b74`；导入 **4,327s**（npp 对照 214s / 218s）。
- 内存峰值超默认 16GB 运行器，靠**加 swap + 停 Gradle daemon** 完成（provenance 已记 runner 配置）；这是成本读数，不是判据。

### 五、订正与落点

1. **`4193` 订正为「单次读数、非基线」**（本片设计 7 处）：`docs/programdb/design/l2-slice-datatype-settings-design.md:26`（文首）、`:52`（§1.1 表）、`:170`（§2.2 表）、`:175`（§2.2 结论）、`:365`（§5.3 风险 2）、`:409`（§5.5 待验证 6），另 `:213`/`:295` 为引用行。
2. **判据措辞改「同库两腿 + 跨进程归一化」**：`:160`、`:211`、`:292`。
3. `STAGE-INDEX.md`：`:50`（§2 编号行）、`:207`（§4.1 详情行）、`:240`（2026-12-24 更新注）。
4. `decision-log.md`：`:231` 索引行；`:241` 未发号条目 10 → 11 条、收号自检改「最大 `DA236`、建议 `DA240`、`DA237`–`DA239` 已占、本单写 `DA-待发号`」。

**待订正位置（本单不改，逐处列明）**

| 位置 | 原文要点 | 处置 |
|---|---|---|
| `docs/programdb/decision-log-da153-slices.md:2111` | ⑤ 未闭，全分析 `2/1/4193/1` | 历史 `DA-待定-ls5d` 正文，保留；新口径见本条 |
| `docs/programdb/decision-log-da153-slices.md:2131` | `2 / 1 / 4193 / 1` | 同上 |
| `docs/programdb/decision-log-da153-slices.md:2145` | 待验证项 5（全分析 4193 行） | 同上 |
| `docs/programdb/rust-core-boundary-contract.md:935` | 全分析 `2/1/4193/1` 不可判 | 与「单次读数、非基线」不冲突，保留；建议后续加注 |
| `docs/programdb/STAGE-INDEX.md:238` | 2026-12-21 注引用 `4193` | 历史注记保留；`:240` 已给新口径 |

> 计数口径：`docs/programdb` 内 `4193` 共 **12 处**——本片设计 7 处已订正、上述 5 处列出；另 `Ghidra/Configurations/Public_Release/src/global/docs/ChangeHistory.md:1827` 一处为无关同数字，不计。

### 六、残余

- ① 仍**未闭**（无 `LS-5d` 立目的逐表 digest 差分对；两张 `#0` 旧快照早于 LS-4 `M1`），`M1` 未开工。
- `node.exe` 成本（4,327s / swap / 停 daemon）只作 provenance，不作判据。
- 上述 5 处历史/旁支 `4193` 未改，已列「待订正位置」。
- 证据仅在 artifact `ls5d-coverage-normalized-evidence`，未入仓。

---

## DA-待发号 `LS-5d` ① 闭（四表两语料 digest 对 + 两张 `#0` 复跑 + §3.6 行号订正）（2026-12-24）

**日期**：2026-12-24　**文档基线**：`6a8ef52b`（`master`，PR #89 已合）；**证据基线**：`84d73f80`
**状态**：`LS-5d` 判据 ① **已闭（全闭，非 `PROVISIONAL`）**；⑤ 保持已闭；`M1` **仍未开工**。本单 **docs-only**，不改产品代码/ABI/`.gbf` 布局/开关默认。
**编号**：全文写 `DA-待发号`（发号权留给后续台账单）。收号自检（2026-12-24，`6a8ef52b`）：最大正式号 `DA236`；**建议号 `DA241`**——`DA237`–`DA240` 已被四张未发号单占用；与 `decision-log.md:242` 一致。

### 一、① 判据与读数

证据：run `51395194203` / artifact `ls5d-m0-digest-pair-evidence`，基线 `84d73f80`；证据分支 `docs/ls5d-m0-evidence`（PR #90），四腿 `report.md` 在 `docs/programdb/evidence/ls5d-m0/20261224-{npp,node}/{java,native}/`。每格为 **`keyfnv` / `bodyfnv`**（两腿同值）。

| 表 | npp `rows` | npp `keyfnv`/`bodyfnv` | node `rows` | node `keyfnv`/`bodyfnv` |
|---|---:|---|---:|---|
| `Default Settings` | 2 | `88201eb960ff62b2` / `1da274efee8465ea` | 2 | 同 npp |
| `Default Settings Names` | 1 | `a8c7f732281a3812` / `ade6ff3bbd0a55ba` | 1 | 同 npp |
| `Instance Settings` | 22,254 | `17b33660257c078a` / `281928da411eb090` | 122,626 | `578563073e233272` / `1bc5ee42e64b5951` |
| `Instance Settings Names` | 1 | `a8c7f732281a3812` / `72338b330af13583` | 1 | 同 npp |
| `Default Settings#0` | 2 | `5757a8d7e22bdcd1` / `cbf29ce484222325` | 2 | 同 npp |
| `Instance Settings#0` | 22,254 | `4a320a62cfd62b03` / `cbf29ce484222325` | 122,626 | `8d5f4cefe6db7d72` / `cbf29ce484222325` |

按 §4.2 `C1`–`C6` 口径登记（C3/C4/C6 不在 ① 范围，不写通过）：

| 判据 | 读数 | 登记结论 |
|---|---|---|
| `C1` 空形状 | 本轮非 `-noanalysis` 口径（四表有行），`ver`/`root` 未在本轮采样 | N/A；`C1` 仍由 `-noanalysis` 轮承担 |
| `C2(a)` 索引兄弟 count | `Default Settings#0` == 主表 2；`Instance Settings#0` == 主表 22,254 / 122,626 | 通过 |
| `C2(b)` 多重集 | npp `Default Settings` 2/2 FNV `0c8d932fb3e41d1e`、`Instance Settings` 22,254/22,254 FNV `f4dff31bf8ec9e50`；node 前者 2/2 同 FNV、后者 122,626/122,626 FNV `faec84924757c46d`；两语料 `MULTISET-RESULT PASS` | 通过 |
| `C2(c)` 两腿 digest | 上表两腿同值 | 通过 |
| `C3` 构造负载 | 不在 ① 范围（`M1` 项） | N/A |
| `C4` 名索引语义 | 不在 ① 范围（`M1`/`M2` 项） | N/A |
| `C5` 无 JVM 读 | 四次 `dbdump --verify` exit 0 `RESULT: PASS`；`#0` 复跑 npp 2 / 22,254、node 2 / 122,626，均 PRESENT / `reader=ok`，无 `ABSENT` | 通过 |
| `C6` 非退化 | 本轮未跑（`M2` 出口） | N/A |

### 二、归因旁证（支撑已记机制事实）

同一 `node` 语料、同一构建下：本轮 `Instance Settings` `bodyfnv` **`1bc5ee42e64b5951`**、`Instance Settings#0` `keyfnv` **`8d5f4cefe6db7d72`**，与 ⑤ 的 **`051fe48fb19dfed9`** / **`0b8dd0b0ac7d40ce`** 不同；而主表 `keyfnv` 两次均为 **`578563073e233272`**。即**主表键集合稳定、变化的是行体（`AssociationID` 与行键的配对顺序）**，与 `DA-待发号`（⑤ 单）记的「跨进程导入不逐字节可复现、根因是创建顺序而非随机 `UnID`」一致。

### 三、① 全闭的依据（不写 `PROVISIONAL`）

- `LS-4` `M1` 只读路径**已验收**：`STAGE-INDEX.md:49`（「`M1` 只读路径 2026-12-10 验收」）、`design/l2-slice-code.md:31`（「前置已由 `LS-4` `M1` 补」）。
- 本轮两张 `#0` 复跑在其之后，`PRESENT`/`reader=ok`、无 `ABSENT`，满足 ① 的「两张 `#0` 在 LS-4 `M1` 之后复跑」；无需 owner 书面「预演许可」。
- 故 ① 记**全闭**，不记 `PROVISIONAL`；`M1` 仍未开工是排期状态，不是判据缺口。

### 四、§3.6 行号订正与落点

1. **§3.6 四个 `Table.java` 行号按现盘整体 +27 订正**（`design/l2-slice-datatype-settings-design.md:257` 表）：`R1` `2356-2364`、`R2` `1283-1300`、`R3` `2769-2781`、`R4` `2503-2513`（原 `2329-2337` / `1256-1280` / `2742-2761` / `2476-2486`）。
2. 片设计登记：`:16`（文首）、`:156`（① 行）、`:203`（§2.5 第 1 步）、`:211`（§2.5 补注）、`:332`（新增 §4.2.1 读数表）。
3. `STAGE-INDEX.md`：`:50`、`:207`（状态行）、`:241`（2026-12-24 ① 闭更新注）。
4. `decision-log.md`：`:232` 索引行；`:242` 未发号条目 11 → 12 条、收号自检改「最大 `DA236`、建议 `DA241`、`DA237`–`DA240` 已占、本单写 `DA-待发号`」。

### 五、残余

- `M1` **未开工**（①⑤ 已闭，具备开工条件；排期另定）。
- **`4193` 待订正位置未动**（与前单一致）：`docs/programdb/decision-log-da153-slices.md:2111`、`:2131`、`:2145`（历史 `DA-待定-ls5d` 正文）；`docs/programdb/rust-core-boundary-contract.md:935`；`docs/programdb/STAGE-INDEX.md:238`（2026-12-21 历史注，`:241` 已给新口径）。另 `Ghidra/.../ChangeHistory.md:1827` 一处无关同数字，不计。
- 证据在 PR #90 分支与 artifact，未入 `master`。

---

## DA-待发号 `LS-5d` `M1` 闭（基线 trace + C6 锚点重钉 + §4.1/§4.3 十一条回填）（2026-12-24）

**日期**：2026-12-24　**文档基线**：`0aa9fec0`（`master`，PR #91 已合）
**状态**：`LS-5d` `M1` **已闭**；`M2` 未开工。本单 **docs-only**，不改产品代码/ABI/`.gbf` 布局/开关默认。
**编号**：全文写 `DA-待发号`（发号权留给后续台账单）。收号自检（2026-12-24，`0aa9fec0`）：最大正式号 `DA236`；**建议号 `DA242`**——`DA237`–`DA241` 已被五张未发号单占用；与 `decision-log.md:243` 一致。

### 一、裁定

1. **`M1` 关账判据**＝§4.1 `M1` 交付物齐（含 `read-trace.txt`）+ ①⑤ 已闭 + 非退化锚点按 C6 以本轮复跑为准。三项全中，记**已闭**。
2. **锚点重钉**：C6 以 run `51415871569` 为准；**历史 DB `643`/SM `1225` 与 DA220 的 `641`/`1196` 只作历史参考，不作判据**。
3. **名表 `ABSENT` 记 `no-production-caller`**（`R1`/`R2`/`R4`），不折 0、不写成失败；`R3` 只记 `nonMigrated.initNameMaps`；`Default Settings` 的 `R3` 为 1 `migrated` + 1 `nonMigrated.addAllValues`。
4. 本单不改代码、ABI、`.gbf` 布局、开关默认；`M2` 未开工。

### 二、锚点复跑（A）

- 来源：PR #92 / commit `7d4366ed` / run `51415871569`。
- `:DB:test` **`645/0/0/30`**（**54 类**）；`:SoftwareModeling:test` **`1236/0/0/4`**（**140 类**）；失败集 **`new=0 gone=0`**；skipped **30/4 未变**。
- 增量＝PR #88 的 `DirectWriteMaxKeyTest` **2** 个 + `DirectWriteMaxKeyStructureTest` **1** 个 + PR #89 的 `SettingsNativeRowSwitchTest` **10** 个。
- 落字：片设计 `:205`（§2.5 第 4 行）、`:498`（§7.2 第 5 步）、`STAGE-INDEX.md:50`、`:207`、`:242`。

### 三、`M1` 基线 trace（B）

- 来源：分支 `docs/ls5d-m1-trace` / commit `edda2cad`。
- npp **44,533 行**（sha `a160f07f…2b844`）、node **245,277 行**（`dc0028c3…8e6527`）；**两次独立重跑 sha 相同**。
- `RESULT: PASS tables=4 present=4 absent=0`；`R2-END count=rows delta=0`；`R1-END entries=rows errors=0`；`TRACE-FNV` npp **`028afaa82eae5563`**、node **`d1144cd9a7ec0204`**。
- 两张名表 `R1`/`R2`/`R4` 全 `ABSENT`（`no-production-caller`），`R3` 仅 `nonMigrated.initNameMaps`；`Default Settings` 的 `R3` 为 1 `migrated` + 1 `nonMigrated.addAllValues`。
- 落字：片设计 `:284`（§4.1 `M1` 行）、`:14`/`:21`（文首）、`:163`（§2.1 结论）、`STAGE-INDEX.md:50`、`:207`、`:242`。

### 四、§4.1/§4.3 十一条逐条处置

| # | 待补条目 | 处置 | 落点 |
|---:|---|---|---|
| 1 | `M1` 交付物未写产出工具与执行形态 | **改**：补 `tools/ls5d-m1/SettingsReadTrace.java` + `run-ls5d-settings-trace.sh`，写明无 headless 发行包时走 `db.DBHandle(File)` 只读直开 `.gbf` | 设计 `:284` |
| 2 | 缺 trace 三列口径与 `table` 标识集合 | **改**：`table`/`entry`/`caller` 三列；`table`＝四表名（空格换 `_`）或 `<主表>#0` | 设计 `:269` |
| 3 | `M1` 行状态仍写「未开工（①⑤ 未闭）」 | **改**：改「已闭（2026-12-24）」并附 trace 读数 | 设计 `:284` |
| 4 | §2.5 第 3 步「骨架未落」 | **改**：「已落（PR #89 `6a8ef52b`）」——`SettingsNativeRowSwitch` 默认 `false`、零产品调用点、`SettingsNativeRowSwitchTest` 10 例 | 设计 `:204` |
| 5 | `caller` 矩阵与计数面未进片设计 | **改**：补 `migrated` / `nonMigrated.addAllValues` / `nonMigrated.initNameMaps` / 删路径复用同入口不重复出数据行；`rowReads` 只计真正触表那次、`addAllValues` 单列 `fullScans`（`M2` 再扩） | 设计 `:271` |
| 6 | §3.6 缺入口→表标识映射 | **改**：`R1`/`R4` 记 `<主表>#0`；名表 `R1`/`R4` 记 `ABSENT reason=no-indexed-column`；名表 `R2` 记 `ABSENT reason=no-production-caller` | 设计 `:268` |
| 7 | §4.3 必交清单缺 `read-trace.txt` | **改**：加入每腿必交，注明工具与执行形态见 §4.1 | 设计 `:370` |
| 8 | `<leg>` 只有 `java\|native` | **改**：补 `switchoff`（五开关全 `false` 单腿基线，`nativeL2IndexRow` 必须显式钉 `false`） | 设计 `:366` |
| 9 | 缺 trace 首尾行固定字段 | **改**：首行 `LEG requested ...` 记五开关请求值；尾行 `RESULT ... tables/present/absent` + `TRACE-FNV` 派生行（比较时排除） | 设计 `:372` |
| 10 | 缺 trace 边界声明 | **改**：不含 digest/oracle、不做行等价断言、不采样 `NativeIndexFieldIterator` 计数（`C2(c)`/`C5` 归 M0 ① 与 `M2`） | 设计 `:373` |
| 11 | 缺原始 trace 落盘位置口径 | **改**：原始在 `/home/trae/ls5d-m1-evidence/20261224-{npp,node}/`，仓库只存报告与 sha256（同 DA230「证据只在 artifact」） | 设计 `:374` |

> 11 条**全部改**，无「不改」项；无判据放宽、无历史 DA 正文改动。

### 五、落点

1. 本条（`DA-待发号`）。
2. `design/l2-slice-datatype-settings-design.md`：`M1` 行 `:284`、`§2.5` 第 3/4 步 `:204`–`:205`、`§3.6` `:268`–`:271`、`§4.3` `:366`–`:374`、`§7.2` `:498`、文首 `:14`/`:21`、`§2.1` `:163`。
3. `STAGE-INDEX.md`：`:50`、`:207`、`:242`（2026-12-24 `M1` 闭更新注）。
4. `decision-log.md`：`:233` 索引行；`:243` 未发号条目 12 → 13 条、收号自检改「最大 `DA236`、建议 `DA242`、`DA237`–`DA241` 已占、本单写 `DA-待发号`」。

### 六、残余与待 owner 裁定

- **待 owner 裁定**：① `M2` 开工排期（`M1` 已闭、骨架已落，具备条件）；② 名表 `R1`/`R2`/`R4` 全 `ABSENT` 以 `no-production-caller` 作为 `M1` 闭账依据是否接受（如不认，需补构造调用再测）；③ 原始 trace 是否入仓（现口径只存报告 + sha256）；④ `switchoff` 腿是否作常设第四腿（§4.3 已补名，`M2`/`M3` 是否必跑待定）。
- 证据在分支 `docs/ls5d-m1-trace` 与 `/home/trae/ls5d-m1-evidence/`，未入 `master`。
- `4193` 待订正位置与本片无关，未动（见前单）。

---

## DA-待发号 `LS-5d` `M2a` 闭（读入口接线 + `fullScans` 口径 + `M2` 交付形态定义）（2026-12-24）

**日期**：2026-12-24　**文档基线**：`32488bd8`（PR #95 合并提交）
**状态**：`LS-5d` `M2a` **已闭**；`M2`（写/删取证）**未开工**。本单 **docs-only**，不改产品代码/ABI/`.gbf` 布局/开关默认。
**编号**：全文写 `DA-待发号`（发号权留给后续台账单）。收号自检（2026-12-24，`32488bd8`）：最大正式号 `DA236`；**建议号 `DA243`**——`DA237`–`DA242` 已被六张未发号单占用；与 `decision-log.md:244` 一致。

### 一、裁定

1. **`M2a` 记已闭**：范围仅「读入口接线 + 计数 + 关态等价」，不含写路径；`M2` 定义（写路径取证，行级）**不动**。
2. **`M2` 只加计数与取证，不改任何写语义**；交付形态见 §五。
3. **两条计数口径保留在 `rowReads`**，但 report/文档必须标来源类别（§四）；`M3` 若要纯读口径，再拆非计数重载。
4. 本单不改代码、ABI、`.gbf` 布局、开关默认；`M2` 未开工。

### 二、入库与改动

- PR #95：head `f9c7b424`，合并提交 `32488bd8`；7 文件 **+495/−33**。
- 分文件：`SettingsNativeRowSwitch.java` **+46/−18**；`SettingsDBAdapterV1.java` **+91/−9**；`SettingsDBAdapter.java` **+24/−0**；`DataTypeManagerDB.java` **+2/−2**；`ProgramBasedDataTypeManagerDB.java` **+2/−1**；`SettingsNativeRowSwitchTest.java` **+13/−3**；`SettingsNativeRowWiringTest.java` 新增 **+317**。

### 三、四入口接线与计数口径

- `R1` `findRecords`／`R2` `getRecord(long)`／`R3` `iterator()`／`R4` `indexIterator`，落点都在 **adapter 调用点**（`LS-8` 先例），不在 `Table` 层改写。
- 名表 `R1`/`R4` 记 `no-indexed-column`、`R2` 记 `no-production-caller`，统一 **no-op**。
- 计数：`rowReads`/`nativeDecodes`/`javaDecodes`/`fullScans`；`M0` 类扩 `recordFullScan()` + `fullScans()`，`addAllValues` 全表扫描**单列** `fullScans`，不计入 `rowReads`。
- 删除路径改走 `getSettingsKeysForDeletion`/`getSettingsRecordForDeletion` 默认委托，`V0` **不计数**；`initNameMaps` **不计数**。

### 四、两条口径裁定

1. `getRecords()`/`getRecords(min,max)` **无纯读生产调用点**——分别在 `V0` 升级路径与 `moveAddressRange` 写编排；两者**仍计入 `rowReads`**，标 `upgrade` / `write-orchestration`；`M3` 若要纯读口径再拆非计数重载。
2. `updateSettingsRecord` 的**写前查找**经 `R1`/`R2` 计入 `rowReads`，标 `write-precheck`；不另立计数。

### 五、`M2` 交付形态（本单新增定义）

`M2` ＝写/删路径取证，交付 ① 四表写/删入口清单（枚举生产代码全部调用点）② 写/删计数（在 `M0` 类扩，仅开关开时累加、关态零影响）③ `write-trace` 基线（形态照 `M1` 的 `read-trace`）④ 关态等价证据；**只加计数与取证，不改任何写语义**。落字：片设计 `:286`（`§4.1` `M2` 行）、`:388`（`§4.4`）。

### 六、门禁读数（PR #95）

`cargo fmt --check` exit 0；`cargo test --offline --lib` **683 passed**；`declarations=321 exports=321`；ScopeA PASS；Ratchet `new=0 grown=0 stale=0 unexempted=858 baseline=555`；proxygen `files=3 drift=0 determinism=identical`；mem-regression **152/0/0/0**（23 类）；`:DB:test` **645/0/0/30**（零增量）；`:SoftwareModeling:test` **1246/0/0/4**（1236+10，classes 140→141）；骨架 **20/0/0/0**；`ghidra.program.database.data.*` 关/开两态均 **214/0/0/1**（唯一 skip 与本开关无关）。

### 七、落点

1. 本条（`DA-待发号`）。
2. `design/l2-slice-datatype-settings-design.md`：新增 `§4.1` `M2a` 行 `:285`；`M2` 行 `:286`（交付形态四项）；新增 `§4.4` `:388`；文首 `:14`/`:21`；`§2.1` `:163`。
3. `STAGE-INDEX.md`：`:50`、`:207`、`:243`（2026-12-24 `M2a` 闭更新注）。
4. `decision-log.md`：`:234` 索引行；`:244` 未发号条目 13 → 14 条、收号自检改「最大 `DA236`、建议 `DA243`、`DA237`–`DA242` 已占、本单写 `DA-待发号`」。

### 八、残余与待 owner 裁定

- **待 owner 裁定**：① `M2` 开工排期（`M2a` 已闭、骨架已落）；② `M3` 是否拆出 `getRecords()`/`getRecords(min,max)` 的非计数重载（影响纯读口径与 `C6` 分母）；③ `write-trace` 字段是否照 `read-trace` 三列，或需增 `op`/`semantics` 列；④ `undo/redo strict` 是否仍纳入 `M2` 范围。
- `M2` 门禁只到「关态等价 + 单测」，写/删计数尚无 trace 基线（随 `M2` 交付）。
- 证据在 PR #95 与 CI，未单独入仓。

---

## DA-待发号 `LS-5d` `M2b` 闭（写路径取证 + `W1`–`W8` 转正式 + `moveAddressRange` 缺口登记）（2026-12-24）

**日期**：2026-12-24　**文档基线**：`37673153`（PR #97 合并提交）
**状态**：`LS-5d` `M2b` **已闭**；`M2` **本体未关账**（`M2c` 续）。本单 **docs-only**，不改产品代码/ABI/`.gbf` 布局/开关默认。
**编号**：全文写 `DA-待发号`（发号权留给后续台账单）。收号自检（2026-12-24，`37673153`）：最大正式号 `DA236`；**建议号 `DA244`**——`DA237`–`DA243` 已被七张未发号单占用；与 `decision-log.md:245` 一致。

### 一、裁定

1. **`M2b` 记已闭**：范围＝写面清单 + `write-trace` 关态基线 + 单开态计数 + 关态九项全 0；**不改任何写语义**。
2. **`M2` 本体不关账、定义不动**：构造负载双腿 digest 对、跨引擎互读、undo/redo strict 仍未做，留 `M2c`（片设计 `:300`）。
3. **`W1`–`W8` 编号转正式**（`:272`），原由 `M2b` 工具自定；`bulkClears`/`rangeDeletes` 为**调用级**计数，每行另计 `rowDeletes`。
4. **`moveAddressRange` 缺口如实记**：`RecordIterator.delete()` 绕过 adapter、`rowDeletes` 不可见；**未解决**，`M3` 前必须处置。

### 二、入库与改动

- PR #97：head `dd8cd10b`，合并提交 `37673153`；11 文件 **+1406/−16**。
- 产品 3 个：`SettingsDBAdapterV1.java` **+53/−4**、`SettingsNativeRowSwitch.java` **+108/−12**、`SettingsNativeRowSwitchTest.java` **+70/−0**。
- 工具/证据 8 个：`tools/ls5d-m2/`（README **+109**、`SettingsWriteTrace.java` **+488**、`run-ls5d-write-trace.sh` **+104**）；`evidence/ls5d-m2/`（report **+153**、write-surface **+87**、gaps **+60**、npp report **+86**、node report **+88**）。

### 三、读数

- 写面清单：**表级 14 条 / 编排 19 条**；名表零删除（只增不删）；`V0` 整类只读、`upgrade` 出片不计。
- `write-trace` 关态：npp / node 各 **59 行**；npp sha `c456bf3f…790b`、`TRACE-FNV a72a69fd…`；node sha `7c0a1028…6638`、`TRACE-FNV 5b573356…`；两腿 `RESULT: PASS tables=4 present=4 absent=0`；**两次重跑同 sha**；关态九项计数全 **0**。
- 单开态：两表合计 `rowWrites=16 rowDeletes=12 nameWrites=6 bulkClears=2 rangeDeletes=2`。
- 非退化：`:DB:test` **645/0/0/30**（零增量）；`:SoftwareModeling:test` **1246→1248**（**+2** 本单用例，类数 141 不变）。

### 四、`W1`–`W8` 正式化

写入片设计 `§3.6` 末（`:272`）：`W1` create / `W2` 整记录更新 / `W3` 值更新（miss 落 `W1`）/ `W4` 按行键删 / `W5` 按 association+name 删 / `W6` 批量清空（`bulkClears`）/ `W7` 区间删（`rangeDeletes`）/ `W8` 名表 intern 行（`nameWrites`，观测不是调用）；并注明「编号原由 `M2b` 工具自定、此处转为正式」。

### 五、§4.3 补项

- `<leg>` 补 `switchon`（只开 `nativeSettingsRowCodec=true`，写 trace 用，只读 `COUNTERS`，数据行与 `switchoff` 逐字节相同）。
- 每腿必交补 `write-trace.txt`（工具 `docs/programdb/tools/ls5d-m2/`）。
- 补写侧 `caller` 口径（`:389`）：`migrated`＝`W1`–`W8`；`nonMigrated.*`＝`V0` 升级重写、建表、`RecordIterator.delete()` 直删；首行 `LEG requested ...`、尾行 `RESULT ... tables/present/absent` + `COUNTERS`。

### 六、已知缺口（未解决）

`ProgramBasedDataTypeManagerDB.moveAddressRange` 的搬移删除走 `RecordIterator.delete()` **直删**，绕过 adapter，`rowDeletes` **不可见**（写面清单 #21）。**`M3` 前必须处置**：补 adapter 钩子，或在判据中明确划界（记 `nonMigrated.recordIteratorDelete`、不计入 `rowDeletes`）。落字：片设计 `:422`（`§4.5`）。

### 七、门禁与落点

1. 片设计：`§4.1` `M2b` 行 `:299`、`M2` 行 `:300`；`§3.6` `W1`–`W8` `:272`；`§4.3` `switchon`/`write-trace`/写侧 `caller` `:381`–`:389`；`§4.5` `:422`；文首 `:14`/`:21`；`§2.1` `:163`。
2. `STAGE-INDEX.md`：`:50`、`:207`、`:244`（2026-12-24 `M2b` 闭更新注）。
3. `decision-log.md`：`:235` 索引行；`:245` 未发号条目 14 → 15 条、收号自检改「最大 `DA236`、建议 `DA244`、`DA237`–`DA243` 已占、本单写 `DA-待发号`」。

### 八、残余与待 owner 裁定

- **待 owner 裁定**：① `M2c` 开工排期与范围（构造负载 digest 对 / 跨引擎互读 / undo/redo strict 三项是否一次做完）；② `moveAddressRange` 缺口选「补钩子」还是「明确划界」（影响 `rowDeletes` 完整性与 `M3` 分母）；③ `switchon` 腿是否入常设四腿（读 trace 仍用 `switchoff`）；④ `write-trace` 是否随 `M2c` 增 `op`/`semantics` 列。
- `M2` 本体未关账；`M2b` 只覆盖关态基线与单开态计数，未做双腿 digest 对与跨引擎互读。
- 证据在仓库 `evidence/ls5d-m2/` 与 CI，原始 `work/db.1.gbf` 可再生、未入库。
## DA-待发号 `LS-5d` `M2` 出口判据补写（`§4.2.2` `D1`–`D6` + 三腿 + Q1–Q9 回应；`M2` 仍未关账）（2026-12-24）

**日期**：2026-12-24　**文档基线**：`37673153`（`master`）
**状态**：`LS-5d` `M2` **出口判据已补写**；**`M2` 仍未关账**（三项取证未执行）。本单 **docs-only**，不改产品代码/ABI/`.gbf` 布局/开关默认。
**编号**：全文写 `DA-待发号`（发号权留给后续台账单）。收号自检（2026-12-24，`37673153`）：最大正式号 `DA236`；**建议号 `DA245`**——`DA237`–`DA244` 已被八张未发号单占用；与 `decision-log.md:245` 一致。

### 一、裁定

1. **`M2` 有独立判定集**：新增 `§4.2.2` `D1`–`D6`；不做「把 §4.2 的 `M1` 判据改名」。
2. **归属**：构造负载两腿 digest 对归 `M2`（`D1`）；`M3` 只做「两语料 + 无 JVM 读回 + 非退化复跑」，引用 `D1` 结果**不重做**（`M3` 行已改）。
3. **三腿写死**：`switchoff` / `java` / `native`（取值见 §4.2.2 与 §4.3）。
4. **不加 schema 列**：构造库用独立 `.gbf` + manifest 标识（`constructed=true` / `payload-version` / `leg` / `corpus` / `db-sha256`）。
5. **`undo/redo strict` 收紧为单点**：undo 不读 → redo → 落盘 → digest 与基线一致；放弃 undo 单独 digest。
6. **`M2` 关账条件**＝`D1`–`D6` 全 PASS；任一 FAIL 或 `no_leg` ⇒ FAIL。

### 二、`§4.2.2` 判据与分母

| 判据 | 内容 | 分母 |
|---|---|---|
| `D1` | 构造负载两腿 `count`/`keyfnv`/`bodyfnv` 逐字节相等，四表 `count>0` | 4 表 × 2 腿 × 2 语料 = **16** |
| `D2` | `#0` 与主表 `count` 相等 + 多重集 + 两腿 digest 同 | 2 × 2 × 2 = **8** |
| `D3` | 首 name 索引 `1`、删主行名表 digest 不变、两腿同 | 2 × 2 × 2 = **8** |
| `D4` | 双向互读，逐行逐字段等值 + 两腿 digest 一致 | （4 表 + 2 `#0`）× 2 方向 × 2 语料 = **24** |
| `D5` | redo 后单点 digest 与写后基线一致 | 2 腿 × 2 语料 = **4** |
| `D6` | `switchoff` 九项计数全 `0`；trace 与 `M2b` 关态基线同 | **2** 语料 |

### 三、Q1–Q9 逐条处置

| # | 处置 | 依据/先例 | 落点 |
|---:|---|---|---|
| Q1 | **有独立判据**：`D1`–`D6`；复用 `C2`/`C3`/`C4` 判定式，`C5` 的 `verify` 并入 `D4`；`§4.2` `C1`–`C6` 文本不动 | owner 裁定 | `§4.2.2` |
| Q2 | **归 `M2`**；`M3` 引用不重做；`M3` 行删去「构造负载 digest 对」 | owner 裁定 | `:287` |
| Q3 | **三腿写死**：`switchoff` 全 `false`；`java` 只 `nativeSettingsRowCodec=false`；`native` 只 `true`，其余照生产默认 | owner 裁定 | `§4.2.2`、`:395` |
| Q4 | **不加 schema 列**；独立 `.gbf` + manifest 字段标识 | owner 裁定 | `§4.2.2` |
| Q5 | **补 ⑧ 批量清空**（`removeAllSettingsRecords`，`bulkClears≥1`，名表不变） | owner 裁定 | `:410` |
| Q6 | **分母 24**（6 条 × 2 方向 × 2 语料）；工具＝Java `TableRawDigest` / `dbdump --verify` | owner 裁定 | `§4.2.2` |
| Q7 | **`switchoff` 即「关全部」**：含 `nativeL2IndexRow=false` 与 `nativeSettingsRowCodec=false` | owner 裁定 | `§4.2.2` |
| Q8 | **纳入但收紧为单点**；放弃 undo 单独 digest；分母 4 轮 | **先例**：`LS-6`（`l2-slice-function-design.md`「undo/redo strict 未纳入」）、`LS-7`（`l2-slice-references-design.md:403-404` 同语）；形态取其「不判 undo 中间态」，比较点由 owner 定为 redo 后单点 | `§4.2.2` |
| Q9 | **沿用 `*-pair` 命名**：`evidence/ls5d-m0/<YYYYMMDD>-m2c/<leg>/`，artifact `ls5d-m2-pair`（`D1`–`D3`/`D5`）、`ls5d-m2-interop`（`D4`） | **先例**：`LS-6`/`LS-7` 的 `ls6-m3-pair`、`ls7-m3-pair`（DA233、DA236） | `§4.2.2` |

- **兜底条款落实**：Q1–Q9 均有直接裁定或先例；**无「无先例」项**，故本次无新增移出项。后续若出现无先例项，一律移出 `M2` 关账并记残余（写入 `§4.2.2` 末条）。
- **不复制 `M2b` 正文**：本分支基于 `37673153`，`M2b` 注册分支 `docs/ls5d-m2b-close` 尚未合入；`D6` 只引用 `M2b`（PR #97）读数，合并顺序由入库单处理。

### 四、落点

1. 片设计：`§4.2.2` `:365`（`D1`–`D6` + 三腿 + 标记/工具/形态/归属/目录）；`M2` 行 `:286`（状态「未开工（出口判据已补）」、交付物加 ⑤）；`M3` 行 `:287`（引用不重做）；`§4.3` `:395`（三腿取值）、`:410`（⑧ 批量清空）；文首 `:14`/`:21`。
2. `STAGE-INDEX.md`：`:50`、`:207` 状态补「`M2` 出口判据已补写、仍未关账」，`:243`（2026-12-24 更新注）。
3. `decision-log.md`：`:235` 索引行；`:245` 未发号条目 14 → 15 条、收号自检改「最大 `DA236`、建议 `DA245`、`DA237`–`DA244` 已占、本单写 `DA-待发号`」。

### 五、残余与待 owner 裁定

- **待 owner 裁定**：① `M2c` 执行排期与是否按 `D1`–`D6` 一次执行；② `D5` 「每语料每腿 1 轮」是否足够；③ `D4` 方向 A 的 Java 读回是否接受 `TableRawDigest` 的 in-JVM 读数（不另落盘）；④ `M2b` 注册分支与本次分支的合并顺序。
- `M2` 仍未关账；`D1`–`D6` 全 PASS 才可关。
- 缺口报告 Q1–Q9 已全部回应；无未归因项。
