# ProgramDB 决策日志（索引）

> 全局 DA 编号与反汇编切片共用：`DA0`–`DA10`、`DA18`–`DA21`、`DA23` 在 `docs/disassembly/decision-log.md`，`DA11`–`DA17`、`DA22`、`DA24` 散在 `docs/disassembly/review/HARDENING-REPORT.md`、`docs/disassembly/E2E-VALIDATION.md`、`docs/programdb/design/decision-input.md` 与 `docs/programdb/stage0-acceptance.md`（2026-12-11 出口评审核对；此前只写「见 docs/disassembly/decision-log.md」，与实际声明位置不符）。本文件只收 ProgramDB 路线（切片③）的决策。
> 硬约束：协调者只写文档/派发/核验（m02449，m06219 澄清只限协调者本人）；产品代码由 subagent 落地；subagent 耗尽只在原 agent 续（m06651/m06654）。
> 编排（2026-12-13 重构）：本文件为索引存根，正文按 DA 号段拆在同目录四个分片中（见下表）；新条目追加到当前末分片，DA 号永不重编号。迁移前单文件版本见 git 历史（`ffa577ccbbb4a235439dca14872f2a7fd8ff371a` 的 `docs/programdb/decision-log.md`）。

## 分片地图

| 号段 | 文件 |
|---|---|
| DA25–DA63（L0/L1 地基） | [decision-log-da025-063-l0-l1.md](decision-log-da025-063-l0-l1.md) |
| DA64–DA91（L2 定义与 LS 立项） | [decision-log-da064-091-l2-definition.md](decision-log-da064-091-l2-definition.md) |
| DA92–DA119（code 合入与 M3） | [decision-log-da092-119-code-merge.md](decision-log-da092-119-code-merge.md) |
| DA120–DA152（LS 各片推进） | [decision-log-da120-152-slices.md](decision-log-da120-152-slices.md) |

> 文件名号段为拆分时口径（2026-12-13）；DA153 已追加在末分片尾部，文件名不随追加改动。

## 全局索引

| 编号 | 标题 | 分片 | 备注 |
|---|---|---|---|
| DA25 | A 模式改为过渡期 + `.gbf` 默认写旧格式（2026-11-26） | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA26 | undo 分两层：buffer 级第 1 步必做，Program 级后置（2026-11-26） | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA27 | L0 步骤 3 收口：flush 返回值语义、P2 实证、字节门禁正式废弃（2026-11-26） | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA28 | L0 步骤 4 S2：`BufferMgr` 变门面，Java 实现留作对照（2026-11-26） | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA29 | L0 步骤 4 S3：保存面（save/saveAs/参数）迁 native（2026-11-26） | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA30 | L0 步骤 4 S4：越界路径收口（整实例回退 / 干净 no-op + 固定文本 + 零 downcall）（2026-11-26） | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA31 | 缓冲文件改名必须通知 native 句柄：新增 `gn_bfile_set_path`（2026-11-27） | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA32 | S5 重新定位：native 覆盖的是瞬态数据库，拆桥暂缓（2026-11-27） | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) | 部分被 DA50 推翻（见 DA50 标题） |
| DA33 | 步骤 5 MVP 验收完成：功能面通过（含 2 项带条件），性能门禁 G6 FAIL（2026-11-27） | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA34 | `canRecover` 静态探测必须看磁盘，不能看模式（2026-11-27） | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA35 | 并发缺陷：门面 native 分支必须复刻 Java 锁序，Rust 端并发要排队不能报错（2026-11-27） | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA36 | D2-b 两轮优化的结果与判定：G6 仍 FAIL，微优化已到收益递减（2026-11-27） | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA37 | `.gbf` 缓存读回不是 native 独有开销：G6 的 ≤+5% 靠缓存行为不可达（2026-11-27） | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA38 | JMH 空 downcall 下限：FFI 边界仅 ~20 ns，2.71 µs 是 native 侧真实工作（2026-11-27） | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA39 | L1 成本实测：记录级 ΣN=4.29M、c_allow≈468–478 ns，G6 可达但 ABI 必须"逐条 + 迭代器按页批量" | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA40 | L0 未归因开销（约 2.5 µs/call）必须先查清，L1 结论改为「有条件可行」 | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA41 | iterNext 复测：真实值 955,463，ΣN=4,972,249（距 5M 仅 0.56%），C 组下限≈iterCreate 成立 | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA42 | 归因完成：2.5 µs 随每次调用走（98.9% 归因），L1 逐条记录级 ABI 不可行 | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA43 | L1 路线待两个便宜实验定标：实验1（去 4 KB 拷贝）与实验2（L1 竖切原型） | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA44 | 实验1 结果：46 GB 分配/GC 放大属实，胶水降到 286 ns（未到 200 ns），但固定成本 0.65 µs 仍在 2.1 s 硬预算内 | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA45 | 实验2（L1 竖切原型）：记录级含编解码 124–135 ns/call ≤ 0.78 µs，L1 走逐条 + 迭代器首页带回 | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) | 架构结论被 DA62 撤销（实测事实保留） |
| DA46 | L0 收口裁决（用户 m12096）：G6 FAIL 已知不再修、native 默认关闭、L0 功能达标；G6 硬门禁原样迁 L1 | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA47 | G3 第1批盘点：本地已有大语料可用，跨架构/旧版本仍是缺口 | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA48 | 文档治理：清除过时/矛盾表述（2026-11-27） | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA49 | G3 第2步验收：大语料双周期对拍 4/4 PASS（2026-11-27） | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA50 | L1 设计裁决：推翻 DA32 决定部分（成本摸底先行）、删 Java 限定存储层、linux/mac 后移（2026-11-27） | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA51 | L1 第 1 步定案：范围 B（拆 B1/B2/B3）、远程 (b) 暂缓、"成本翻倍"不成立（2026-11-27） | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA52 | B1 详细设计评审：有条件通过（ChainedBuffer 口径需拍板）（2026-11-27） | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA53 | L1 B1 实现与功能验收通过（2026-11-28） | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA54 | L1 B2 实现与 G5 崩溃恢复验收通过（2026-11-28） | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA55 | L1 B3 设计批准：方案 A 与“超出摸底范围”口径（小决策）（2026-11-28） | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA56 | L1 B3 实现与验收通过（2026-11-29） | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA57 | 第 1 步（B1/B2/B3）全部完工：change-map、崩溃恢复、版本文件读侧已在 Rust；推进 L1 主体（2026-11-29） | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA58 | L1 主体 Table/DBRecord 详细设计批准（2026-11-29） | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA59 | native table 三开关门控（2026-11-29） | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA60 | L1 原生 B+ 树持久化引擎详细设计批准（2026-11-29） | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA61 | DA45 增量修订批准：新增锚点窗口打开入口（2026-12-01） | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA62 | 撤销 DA45 的 ABI 形状结论（2026-12-01） | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) |  |
| DA63 | G6 目标口径：不惜代价达标，允许改 L0 buffer ABI 与重写存储引擎；设计先行（2026-12-02） | [decision-log-da025-063-l0-l1](decision-log-da025-063-l0-l1.md) | 部分被 DA64（L2 行）/ DA65（门禁行）取代，作废清单见 DA66 |
| DA64 | L2 的定义：业务域纵向迁移（用户裁定，A6 正式答案）（2026-12-06） | [decision-log-da064-091-l2-definition](decision-log-da064-091-l2-definition.md) |  |
| DA65 | G6 门禁口径变更：2.1 s / 5 % → 6.0 s / 10 %，G6 记 PASS（2026-12-06） | [decision-log-da064-091-l2-definition](decision-log-da064-091-l2-definition.md) |  |
| DA66 | 记账作废清单：因「G6 未达预期 ⇒ L2 押后」而写下的全部表述（2026-12-06） | [decision-log-da064-091-l2-definition](decision-log-da064-091-l2-definition.md) |  |
| DA67 | L2 切片编号体系 `LS-n` 与 LS-1 立项：D2 例外、片完成=到 M3、错误分类债务（2026-12-06） | [decision-log-da064-091-l2-definition](decision-log-da064-091-l2-definition.md) |  |
| DA68 | LS-1 M2 开工：D8 前置只对 M3 生效、M2 范围按实测收窄（2026-12-07） | [decision-log-da064-091-l2-definition](decision-log-da064-091-l2-definition.md) |  |
| DA69 | UC-C2 设计草案提交：记录号与字段键（2026-12-07） | [decision-log-da064-091-l2-definition](decision-log-da064-091-l2-definition.md) |  |
| DA70 | 最终目标定稿：Rust 版 Ghidra 引擎的三种部署形态（2026-12-07） | [decision-log-da064-091-l2-definition](decision-log-da064-091-l2-definition.md) |  |
| DA71 | T3 必须打开原生库；分阶段推进，当前阶段只做存储（2026-12-07） | [decision-log-da064-091-l2-definition](decision-log-da064-091-l2-definition.md) |  |
| DA72 | 修正形态的阶段定位：T1 过渡、T2 终态、T3 暂缓（2026-12-07） | [decision-log-da064-091-l2-definition](decision-log-da064-091-l2-definition.md) |  |
| DA73 | 反编译器保持 C++/FFI；JVM 摆放按「对象模型归属」判定（2026-12-07） | [decision-log-da064-091-l2-definition](decision-log-da064-091-l2-definition.md) |  |
| DA74 | 路线确认：R/L 为中间态、P 为终态形状；承诺无 JVM 依赖（2026-12-07） | [decision-log-da064-091-l2-definition](decision-log-da064-091-l2-definition.md) |  |
| DA75 | M3 的基线：内存表早就在内核里（2026-12-07） | [decision-log-da064-091-l2-definition](decision-log-da064-091-l2-definition.md) | DA74 内 ### 子节（父条目 DA74） |
| DA76 | 行级 trace 的位置、形状与第一份结果（2026-12-07） | [decision-log-da064-091-l2-definition](decision-log-da064-091-l2-definition.md) | DA74 内 ### 子节（父条目 DA74） |
| DA77 | 记录级差分通过 + 门禁脚本的假绿来源（2026-12-07） | [decision-log-da064-091-l2-definition](decision-log-da064-091-l2-definition.md) | DA74 内 ### 子节（父条目 DA74） |
| DA78 | M3 第 3 项闭环、所有权审计、第 4 项范围（2026-12-08） | [decision-log-da064-091-l2-definition](decision-log-da064-091-l2-definition.md) |  |
| DA79 | M3 第 4 项闭环：无 JVM 读库（2026-12-08） | [decision-log-da064-091-l2-definition](decision-log-da064-091-l2-definition.md) |  |
| DA80 | 「管理器释放后 close 该不该被拒」的裁定（2026-12-08） | [decision-log-da064-091-l2-definition](decision-log-da064-091-l2-definition.md) |  |
| DA81 | `LS-1` 状态写实、全领域表清单实测与 `LS-3`（符号域）立案 | [decision-log-da064-091-l2-definition](decision-log-da064-091-l2-definition.md) |  |
| DA82 | 无 JVM 读取器放大到真实工程：57/57 行数一致、10 张表 9 张内容逐位相同 | [decision-log-da064-091-l2-definition](decision-log-da064-091-l2-definition.md) |  |
| DA83 | 无 JVM 可读证据工具化（`dbdump --verify`，2026-12-08） | [decision-log-da064-091-l2-definition](decision-log-da064-091-l2-definition.md) | DA82 内 ### 子节（父条目 DA82） |
| DA84 | `UC-C3`/`UC-C4` 证据关账：从「已实现」到「DoD 关闭」（2026-12-08） | [decision-log-da064-091-l2-definition](decision-log-da064-091-l2-definition.md) |  |
| DA85 | `§3-2` 适用范围裁定：A5/C1 只约束「删 L1 存储层 Java 双实现」，不构成 L2 单片入口前置（2026-12-08） | [decision-log-da064-091-l2-definition](decision-log-da064-091-l2-definition.md) |  |
| DA86 | 引擎选择会改变 datatype 记录键编号：`Data.Type ID` 不同、语义相同（2026-12-08） | [decision-log-da064-091-l2-definition](decision-log-da064-091-l2-definition.md) |  |
| DA87 | `LS-2` 立项复核：§3 六条逐条打勾（2026-12-08） | [decision-log-da064-091-l2-definition](decision-log-da064-091-l2-definition.md) | 被 DA89 更正结论、DA96 自我更正（原文保留） |
| DA88 | `Data.Type ID` 随引擎变化：根因是 PE 延迟导入的哈希序，已修（2026-12-08） | [decision-log-da064-091-l2-definition](decision-log-da064-091-l2-definition.md) |  |
| DA89 | `LS-2` / `LS-4` 入口复核的第二轮：① 被推翻，两片均不立项（2026-12-09） | [decision-log-da064-091-l2-definition](decision-log-da064-091-l2-definition.md) |  |
| DA90 | `LS-2` 收窄范围后立项：`Comment History` 出片为 `LS-2b`（2026-12-09） | [decision-log-da064-091-l2-definition](decision-log-da064-091-l2-definition.md) |  |
| DA91 | L2 ABI 扩展裁决：错误码 A 方案、新域 family tag、符号清单前置与共享 FFM 基座（2026-12-07） | [decision-log-da064-091-l2-definition](decision-log-da064-091-l2-definition.md) |  |
| DA92 | 三个工厂文件：本机与本仓全部分支均无，待提供路径（2026-12-07） | [decision-log-da092-119-code-merge](decision-log-da092-119-code-merge.md) |  |
| DA93 | `Table.rebuild()` 的 maxKey 比较方向：只登记不修（2026-12-07） | [decision-log-da092-119-code-merge](decision-log-da092-119-code-merge.md) |  |
| DA94 | `l2/code` 合入 master、分支 DA 改号与 shell32 基线复跑（2026-12-09） | [decision-log-da092-119-code-merge](decision-log-da092-119-code-merge.md) |  |
| DA95 | `l2/code`：code 投影跨程序句柄污染 —— 修复与端到端 A/B（2026-12-09） | [decision-log-da092-119-code-merge](decision-log-da092-119-code-merge.md) |  |
| DA96 | `l2/code`：`LS-2` 的 L2 条款裁决（`-noanalysis` 基线是唯一门槛）+ 对 `DA87` 的自我更正（2026-12-09） | [decision-log-da092-119-code-merge](decision-log-da092-119-code-merge.md) |  |
| DA97 | `l2/code` 真正合入 master：合并提交、门禁复跑与 shell32 基线在 master 上复跑（2026-12-09） | [decision-log-da092-119-code-merge](decision-log-da092-119-code-merge.md) |  |
| DA98 | — | — | 无正文条目；仅编号占用登记（DA94/DA97/DA100 文内提及） |
| DA99 | `LS-4` `M1`：只读字节键的范围裁定与契约登记（2026-12-09） | [decision-log-da092-119-code-merge](decision-log-da092-119-code-merge.md) | DA100 内 ### 子节（父条目 DA100） |
| DA100 | （原 `DA-待定 mem-row1`）`LS-4` 语义裁决与前置①改正：索引 backing table 是真正的存储缺口（2026-12-09） | [decision-log-da092-119-code-merge](decision-log-da092-119-code-merge.md) |  |
| DA101 | `LS-4` 立项：内核前置已由 `M1` 证据补齐，进入 `M1-Java`（2026-12-10） | [decision-log-da092-119-code-merge](decision-log-da092-119-code-merge.md) |  |
| DA102 | `LS-4` `M1-Java` 实施记录：内核反向/区间 + Java 行流开关 + 双语料差分 PASS（2026-12-10） | [decision-log-da092-119-code-merge](decision-log-da092-119-code-merge.md) |  |
| DA103 | `LS-4` `M1` 收益裁决：产品收益为零，载体是 `Symbols#1` 反向扫描（2026-12-10） | [decision-log-da092-119-code-merge](decision-log-da092-119-code-merge.md) |  |
| DA104 | `LS-4` `M2` 第一项落地：地址索引流的有界区间与反向起点（2026-12-10） | [decision-log-da092-119-code-merge](decision-log-da092-119-code-merge.md) |  |
| DA-待定（LS-4 M1 收口验收） | `LS-4` `M1` 收口验收：只读行流达标，两项定「不迁移」（2026-12-10） | [decision-log-da092-119-code-merge](decision-log-da092-119-code-merge.md) | 未发号（见下方说明） |
| DA-待定（计数器快路径） | 计数器快路径：把每句柄调用计数移出装箱 map（2026-12-10） | [decision-log-da092-119-code-merge](decision-log-da092-119-code-merge.md) | 未发号（见下方说明） |
| DA105 | `l2/code`：code-M2 关账 —— 写路径早在 `Table`，本片只交证据与门禁（2026-12-10） | [decision-log-da092-119-code-merge](decision-log-da092-119-code-merge.md) |  |
| DA106 | `l2/code`：code 投影在事务边界后重绑定句柄（回滚不再抛 `ClosedException`）（2026-12-10） | [decision-log-da092-119-code-merge](decision-log-da092-119-code-merge.md) |  |
| DA107 | `LS-4` 后续 A 片裁决：原生胶水的每次借阅分配是设计使然，本片停车（2026-12-10） | [decision-log-da092-119-code-merge](decision-log-da092-119-code-merge.md) |  |
| DA108 | `LS-4` 后续 3 号分片裁决：解码侧分配不是时间，不动代码（2026-12-10） | [decision-log-da092-119-code-merge](decision-log-da092-119-code-merge.md) |  |
| DA109 | `LS-4` `M2` 写路径裁定：导入期只写 22 行、删除零流量，本片停在探针（2026-12-10） | [decision-log-da092-119-code-merge](decision-log-da092-119-code-merge.md) |  |
| DA110 | `M3` 判据口径：读归内核 + 写留 Java 仅初始化期（2026-12-11） | [decision-log-da092-119-code-merge](decision-log-da092-119-code-merge.md) |  |
| DA111 | 两片收口：`LS-3` `M3` 债务记账、`LS-2` `M2` 停放（2026-12-11） | [decision-log-da092-119-code-merge](decision-log-da092-119-code-merge.md) |  |
| DA112 | `LS-4` `M1` 判据 4 闭合：地址图基址缓存语义在内核表层复测通过（2026-12-11） | [decision-log-da092-119-code-merge](decision-log-da092-119-code-merge.md) |  |
| DA113 | `LS-1` 债务 T1：块级写 ABI 落地、Java 侧不接线（2026-12-11） | [decision-log-da092-119-code-merge](decision-log-da092-119-code-merge.md) |  |
| DA114 | `LS-1` 债务 T2：回灌复用引擎的 `view_epoch`，不新建计数（2026-12-11） | [decision-log-da092-119-code-merge](decision-log-da092-119-code-merge.md) |  |
| DA115 | 字段键表（T3）按收益停车：只补点查 ABI，不搬 `0x34/0x36` 节点族 | [decision-log-da092-119-code-merge](decision-log-da092-119-code-merge.md) |  |
| DA116 | `rebuild` 归内核（T4）停车：真实周期 0 调用 | [decision-log-da092-119-code-merge](decision-log-da092-119-code-merge.md) |  |
| DA117 | `LS-1` 债务 T5：增量镜像就位、默认关闭（2026-12-11） | [decision-log-da092-119-code-merge](decision-log-da092-119-code-merge.md) |  |
| DA118 | LS-1 复核补洞（P0/P1，2026-12-11） | [decision-log-da092-119-code-merge](decision-log-da092-119-code-merge.md) |  |
| DA-待定-ls2b | `LS-2b Comment History` 立项开工：前置已由 `LS-4` `M1` 补齐（2026-12-11） | [decision-log-da092-119-code-merge](decision-log-da092-119-code-merge.md) | 立项条目；其 M3 收口已由 DA143 正式发号，原条目保留 |
| DA119 | `l2/code`：三主表行编解码归内核（code-M3 第一批）（2026-12-11） | [decision-log-da092-119-code-merge](decision-log-da092-119-code-merge.md) |  |
| DA120 | `l2/code`：`Prototypes`/`ContextTable` 行编解码归内核；键分配留 `Table`（code-M3-4）（2026-12-11） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA121 | `l2/code`：交叉打开矩阵与旧工程开/存/重开（code-M3-10）（2026-12-11） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA122 | `l2/code`：M3-5 地址键所有权与契约 §10.1-4 冲突（待 owner 裁决）（2026-12-11） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA123 | `l2/code`：M3-5 地址键裁决取消出片（B）+ M3-6 只读投影路线（C）（2026-12-11） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA124 | `l2/code`：M3-7 `memoryChanged` 失效契约按契约边界收口（2026-12-11） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA125 | `l2/code`：M3-6 只读投影交付（DA123 路线 C 落地）（2026-12-11） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA126 | `l2/code`：M3-6 归并消费落地，code 片按修订范围收口（2026-12-11） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA127 | 登记清理：阶段 A 复核清单与 STAGE-INDEX 注记的两处过期条目（2026-12-11） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA128 | `db/Table`：rebuild 取最大键而非最小键（§11.10 已知偏离修复）（2026-12-11） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA129 | `LS-3` T2 开工：原生索引执行序列立项 + C2-b 认定 + Phase 1 点查原生化（2026-12-11） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA130 | `LS-3` T2 Phase 2：变长索引点查原生化（2026-12-11） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA131 | `LS-3` T2 Phase 3 探针：变长叶内核写格式与 Java 逐字节对拍（2026-12-11） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA132 | `LS-3` T2 Phase 3 第一步：字段键引擎写入口（单叶根，探针级）（2026-12-11） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA133 | `LS-3` T2 Phase 3：字段键分裂与内部分支引擎落地（2026-12-11） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA134 | `LS-3` T2 Phase 3：变长索引维护路由（Java 接线第一批）（2026-12-11） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA135 | `LS-3` T2 Phase 3：固定宽索引维护原生化（2026-12-11） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA136 | `LS-3` T2 Phase 3 收口：全文件双向互读门禁（2026-12-11） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA137 | `LS-1` mem 评审三 Blocker 裁定落地（2026-12-11） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA138 | `LS-1` mem 评审残余收尾：J-M3/J-M6 落地、T-M1 闸门、T-M2 等式断言与 280B 标注（2026-12-11） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) | 「未做」清单其后由 DA139 落地（状态订正段已合并入本条） |
| DA139 | `LS-1` T5 块级写接线与两语料闸门重跑（2026-12-12） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) | 文首副本与文末副本逐字相同，迁移时删除文首副本 |
| DA140 | `LS-3` T2 Phase 4 审计：0x32 路由补齐 + 查询面对账 + 默认不翻（2026-12-11） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA141 | `LS-2` code 评审加固收口：游标代次、迭代器失败态、硬门堵漏（2026-12-12，commit `2e105bb4c4`） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA142 | `LS-3` T2 Phase 4 digest 分歧复现与差分归因：尾段整段缺失、默认不翻不变（2026-12-12） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA143 | `LS-2b` M3 收口：非表所有权口径、四重载接线、台账发号（2026-12-12） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA144 | `LS-3` T2 Phase 4 列级归因：系统性行缺失（非列值损坏）、存量行列值完好、归因未闭（2026-12-12） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA145 | `LS-3` T2 Phase 4 同 JVM 交错压力实验：机制 A 排除、机制 B 为唯一剩余机制、归因仍未闭合（2026-12-12） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA146 | `LS-3` T2 Phase 4 正式 A/B（同字节只读重开）：六腿计数全等、零回退、性能噪声级（2026-12-12） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA147 | `LS-3` T2 Phase 4 机制 B 首偏离 pass 定位：Stack + Decompiler Parameter ID 双 pass（2026-12-12） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA148 | 未登记业务域 L2 登记裁决：七片发号（LS-5～LS-11）、一立一项、三不独立成片（2026-12-12） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA149 | LS-3 T2 写路径正式 A/B 与单线程判据腿（2026-12-12） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA150 | `LS-3` T2 构造期急切 prime 修复：单线程分歧完全塌缩、并行少行机理未闭（2026-12-12） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA151 | `LS-3` T2 消费期回退修复：并行少行机理闭合，行数缺口塌缩、翻默认待正式 A/B（2026-12-12） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA152 | `LS-3` T2 Phase 4 正式 A/B 收口：ON 中位慢 29.4%、行数复原，裁决不翻默认（2026-12-12） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA153 | `L1` G6 门禁口径漂移订正（DA65 基数已过期）：master 双周期复跑 r2 import 绝对差 FAIL、均值 +1.6%，open 两轮显著更快（2026-12-13） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) | 预留号兑现；见下方编号空洞节订正 |
| DA154 | `LS-3` T2 Perfopt 第三刀：维护写 Arena 复用 + 点查表句柄复用，A/B +28.3%（与第二刀 +19.2% 无分辨差），per-call 开销被噪声淹没（2026-12-13） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA155 | `LS-3` T2 Perfopt 第四刀：扫描改共享表句柄懒打开、删构造期 `prime()`，审计计数与行数不变（2026-12-13） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA156 | `LS-3` T2 Perfopt 第五刀：field-key 事务零拷贝借用，六腿中位 +3.5% 达标 ≤+10%、默认续关（2026-12-13） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA157 | `LS-5a` DataType 脊梁子片正式立项：片设计 + 契约 §10.3 落盘，M1 未开工（2026-12-13） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA158 | 翻默认收口：两开关默认 true + 点查 Java BufferMgr 回退缺陷修复，六腿中位 0.0%（2026-12-13） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA159 | `LS-5a` 七项待勘定关账：第 1/2 项关账、M1 开工门满足；第 3/4/6 项口径定稿待 M2（2026-12-13） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA160 | `LS-5a` M1 开工（只读投影骨架 + 两键对拍/悬空 oracle）：开关默认关、七测全绿，M2 等第 3/4/6 项（2026-12-13） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) |  |
| DA171 | T1 目标规格立项：Rust 拥有全部非 UI 语义、Java 保留签名级镜像薄壳（2026-12-14） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) | 修订 DA70/DA72 的 T1 定义；规格 `design/t1-target-spec.md`；§9 九项未决待裁决 |
| DA172 | T1 规格 §9.1 三项裁决：proxy 工具链定案、Java 引擎 oracle-only、API 全量生成分批开通（2026-12-14） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) | 修订契约 §1.3 / §4-D1 / §4-D2；规格 §4.6 / §5.5 / §6.2 / §6.5 / §8 / §9 落字；开关去留与翻默认另立单 |
| DA173 | T1 补地基规格采纳：存储内核 10 条阻塞收口为 `G1`–`G7`，`Q1`–`Q3` 在途（2026-12-14） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) | 规格 `design/t1-foundation-spec.md` 采纳；`t1-target-spec.md` §5.1 缺口表订正；契约 §5 `LS-4` 行订正注记；不含各 `LS` 域 61 条阻塞 |
| DA174 | T1 补地基四项裁决：事件严格逐事件、恢复以 `.grf` 为准、schema 版本对齐 Java、`G3` 取引擎自证（2026-12-14） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) | 解除 `G6`/`G4`/`G5`/`G3` 阻塞；契约 §10 共同不变量第 2 条加订正注记 |
| DA175 | T1 补地基三项修订：`Q3` 引擎只暴露存储版本值、`Q1` 事件队列不得丢事件、`Q2` 理由改写（2026-12-14） | [decision-log-da120-152-slices](decision-log-da120-152-slices.md) | 修订 DA174 的 Q1/Q2/Q3 落法；`GN_E_SCHEMA_VERSION` 登记契约 §3.2；规格 §3 裁决列与 `t1-target-spec.md` §5.1 缺口表同步 |
| DA176 | T1 补片三项裁决：A11 mapped 进首版、A17/A18/A19 终态登记、A13 壳侧尾巴独立小片（2026-12-14） | [decision-log-da153-slices](decision-log-da153-slices.md) | 规格 `design/t1-ls1-memory-spec.md` 采纳；`t1-target-spec.md` §9.2 增设「终态归属登记」；契约 §10.6；`uc-c2-record-keys.md` 状态/D1 订正 |
| DA177 | T1 LS-1 实现批次技术裁定：ABI minor 2 与 `-14/-15` 一次性分配、U2 `flags` bit2=signed_space、end-based 溢出判定、U6 现在一步与 mapped=0 闸门（2026-12-15） | [decision-log-da153-slices](decision-log-da153-slices.md) | 头文件尾部追加 U1/U2 区段；`check-l1-mem-mapped-zero.ps1` 新增；§11.10 与规格 §1.3 新增 A11/U6 债务行 |
| DA178 | T1 LS-1 内存片实现批次收口：U0–U7 全部落地、组合复核通过、残余债务 D1–D7 登记（2026-12-15） | [decision-log-da153-slices](decision-log-da153-slices.md) | 汇总 `evidence/rust-core/ls1/CONTRACT.md`；契约 §10.6 状态行、规格状态行、片设计 §11.10 债务行、STAGE-INDEX 追记同步 |
| DA179 | LS-4 A13 写侧残余归属裁决：另立下沉单，排在 LS-2 之后（2026-12-15） | [decision-log-da153-slices](decision-log-da153-slices.md) | A13 保持阻塞判定不阻断 LS-2；下沉单规格/排期待立 |
| DA180 | LS-2 #17/#18 事件路线：壳提交完成事实、内核拥有事件面；oldValue 壳侧同次调用保留（2026-12-15） | [decision-log-da153-slices](decision-log-da153-slices.md) | 不选全量编排下沉、不选 oldValue=null/重建对象；ABI/详情/统一派发待设计稿 |
| DA181 | LS-2 #10 记录键账目两项裁决：`deleteAll` 新增清表重置导出回到 0；范围只收 native 白名单表（2026-12-15） | [decision-log-da153-slices](decision-log-da153-slices.md) | 不选「内核不回退/Java 也不重置」与「登记冲突暂不动」；非白名单表键分配归各自片；门禁重定义与用例待单元设计 |
| DA182 | LS-2 #17/#18 事件片单元设计定稿：E0 统一派发器（先行）+ E1 内核事件面 + E2 壳接线 + E3 证据；ABI minor bump 0x00010003；gate 不做薄镜像、按 visible 分流、RESTORED 单侧；导出保持 err-out 签名（2026-12-15） | [decision-log-da153-slices](decision-log-da153-slices.md) | 不选共存旧 DLL 可选绑定、不选直接返回 seq、1–8 行事件仍丢弃但计数（另立单）；E2 第 6 处等 #10 收口 |
| DA183 | LS-2 #5 `ContextTable` 版本升级裁决：登记为壳侧编排，暂不迁内核（2026-12-16） | [decision-log-da153-slices](decision-log-da153-slices.md) | 不选内核缺口立项、不选转 LS-5a；存在性/按需建表/`VersionException(upgradable)` 归 `PrototypeManager`，依赖 LS-5 schema 版本语义；新语料出现即按停车 3 复核 |
| DA184 | LS-2 残余 8 条 owner 裁决：全部登记为后续片依赖、不阻断 LS-2 收口（2026-12-16） | [decision-log-da153-slices](decision-log-da153-slices.md) | #7/#8 注释历史与事务 undo、#9/#12/#21 LS-4 索引流、#14 LS-1 mapped span、#15 CodeUnitFactory、#19 共享属性表；不改阻塞判定口径 |
| DA185 | LS-1 文档订正：D1 壳接线闭环回填、A18 终态未实施登记为 D8（2026-12-16） | [decision-log-da153-slices](decision-log-da153-slices.md) | docs-only；D1 九单元已绿（`4d33ec76d3`…`92efb935a1`），A18 三处产品行为零实施（`Table.java:540`/`DBHandle.java:201`/`ConsistencyCheck.java:82`）；不改 DA176 终态裁定、不改代码/开关/`.gbf`；复核 lib 634 / 全量 843 / header 298=298 / mapped 闸门 PASS |
| DA186 | LS-1 收口裁决落字：Q1 下沉内核、Q2 补 overlay 链编码、Q3 登记后续片依赖、Q4 掩码后逐字节（2026-12-16） | [decision-log-da153-slices](decision-log-da153-slices.md) | 落字 target-spec §9.2.2 / 契约 §10.6 / 片设计 §11.10 / STAGE-INDEX §4.1 / ls1/CONTRACT §4；C1（D8）`d80879682e`、D6 `c1dfbc3297`、D4 部分 `2ee91b48f7` 已提交；C2/C4/C5/C3 剩余/C6 待做 |
| DA187 | C2/C5 实施裁决：C2 D-1..D-6 方案 A（append-only+bump 0x0001_0004、UnsupportedOperationException、Uninitialized 独立 status、白名单四项、接受显式失败过渡）、C5 M-DEC-1..7 按设计建议（2026-12-16） | [decision-log-da153-slices](decision-log-da153-slices.md) | 落字 C2/C5 设计状态行；随后 C2 设计稿/门禁基线提交；待开工 C4→C2a/C2b/C2c→C2d→C2e→C5→C2f |
| DA194 | LS-1 C10 实施：测试旁路降为包内可见、门禁新增 R8（2026-12-17） | [decision-log-da153-slices](decision-log-da153-slices.md) | 三个 oracle setter 去 public；产品调用点清零；`db.Table` 进 R8-only 扫描；残余风险＝反射 `setAccessible` 仍可绕过 |
| DA195 | LS-1 C8 实施：mapped 子块创建恢复产品路径（2026-12-17） | [decision-log-da153-slices](decision-log-da153-slices.md) | 删两处 `isMappedOracleForTests()` 守卫、恢复 `updateAddressMapForAllAddresses` 与上游委托；建块行写登记 §9.2.1 A02（后续 C11）；mapped 闸门正向 PASS |
| DA196 | LS-1 C7 实施：产品默认原生、删除 switch-on Java 回退（2026-12-17） | [decision-log-da153-slices](decision-log-da153-slices.md) | `runStructure` 显式失败、`getBlockDBNative` 删除、Java 结构/读写语义迁测试树、开关退休（显式 false 构造期抛）；Scope-A=0、fallback/skipped 恒 0 |
| DA197 | LS-1 C9 实施：双层门禁 + CI（2026-12-17） | [decision-log-da153-slices](decision-log-da153-slices.md) | 目录级扫描 + 角色 + 未分类 FAIL；Scope-A 恒 0；Scope-B 棘轮 baseline 517 键/842 命中；`thin-shell-gate.yml` 五步并设 required check |
| DA-待定-m5 | M5 登记：C9 门禁收口（角色表/棘轮基线/生成物零容忍/CI + Java mem 回归）（2026-12-17） | [decision-log-da153-slices](decision-log-da153-slices.md) | 分支内编号，master 按规则发号；`M5` 为 Mode B 迁移里程碑（非 `LS-1-M1/M2/M3`）；不替代 C11；证据 `evidence/rust-core/m5/CONTRACT.md` |
| DA198 | `DA194` 重号处置：保留 `DA194=C10`，T3 路线改号 `DA198`（2026-12-17） | [decision-log-da153-slices](decision-log-da153-slices.md) | 只改 docs；T3 设计文档/契约旧注改号并保留原号注记；`AbiVerifier.java` 注释为工具源码不改，登记残余 |
| DA199 | LS-1 多字节读/搜索迁 Rust：复用 `gn_mem_get_bytes_at`，新增 append-only 搜索游标与多字节导出（2026-12-17） | [decision-log-da153-slices](decision-log-da153-slices.md) | 不登记终态 Java；端序由壳传布尔值、内核组装；H1（§4.5 proxy 禁循环 vs 取消）以 C9 新增 `cursor-driver` 角色解决，本轮不改脚本；未实现，登记修复单元 |
| DA200 | LS-1 线程模型写死：同步调用方 Java 线程、无 Rust worker、FFM 无 JNI attach/detach、句柄非线程安全（2026-12-17） | [decision-log-da153-slices](decision-log-da153-slices.md) | 锁序 Java→native 单向；无 Rust→Java 回调；搜索游标/close 绑定线程；T1 §9.2 第 7 项关闭 |
| DA201 | `DBIndexedTableTest` 22/24 定性：Binary indexed key `0x35` 不支持，登记修复单元 DBK-1（2026-12-17） | [decision-log-da153-slices](decision-log-da153-slices.md) | `-4=GN_E_ILLEGAL_ARG`；`key_shape` 不接受 `BINARY_OBJ(5)`；不声称已修、不阻断 LS-1；解除=24/24 绿 |
| DA202 | LS-1 C2 剩余 577 与 owner 6 项处置：接受为登记债务，逐项给 owner/终态/解除条件（2026-12-17） | [decision-log-da153-slices](decision-log-da153-slices.md) | #4 新导出由 DA199 解除；#1/#3 门禁口径未校准，阻断「零债务」声明；A 桶剩余归 C2i–C2m/C11/A3；LS-1 片级可收口、T1 语义未全到位 |
| DA203 | C11/A02 建块行写：行/子块归内核，`Address Map` base 行创建留壳（2026-12-18，重建版） | [decision-log-da153-slices](decision-log-da153-slices.md) | 不改签名/不加 `space_name`；base 行需 `Space Name`、地址键归 Java（#9/DA123）；adopt-existing-sub-row 留 Java；登记残项，不阻塞 LS-2 |
| DA204 | LS-2b 三缺陷登记：`createDelete` 起点、历史删除键型、历史全量键型存疑（2026-12-18，重建版） | [decision-log-da153-slices](decision-log-da153-slices.md) | 只登记不修；W3 `70/0/0/18` 的 18 skip＝沙箱无 native runtime，非失败 |
| DA205 | LS-2 code 表范围收口；46 条既有 `:DB:test` 失败登记为残项；沙箱回滚与重建留痕（2026-12-18） | [decision-log-da153-slices](decision-log-da153-slices.md) | 与 `827c7dcc` 逐行一致、0 新增；归属表引擎/DBK；W2 拆分属历史形状损失；重建分支 `ls2/closeout-r2` |
| DA206 | LS-2 收口状态改为带条件：`NativeCodeRowCodecTest#rollbackUndoRedoStayReadableThroughBothPaths` 归 LS-2 范围（2026-12-18） | [decision-log-da153-slices](decision-log-da153-slices.md) | 基线/收口两份名单均在列、0 新增；DA205「46 条均不阻塞」对该条回滚；解除=该用例转绿或经用户确认降级，否则排 `LS-2b`/后续 lane |
| DA207 | LS-4 A13 写侧收口：W1/W2 合入 master、W3b 未下沉（删除不释放）（2026-12-18） | [decision-log-da153-slices](decision-log-da153-slices.md) | PR #1 merge `0f300c92`（父 `52d63c3f`/`05500852`）；CI #13/#14 绿、Ratchet baseline 573；ABI `0x0001_0006` 不变；W3a 判不释放、删除仍 Java；A13 部分收口/阻塞 |
| DA208 | T2 ABI #1/#3：A13 三导出加 `out_root`、错误码 `-12..-15`（2026-12-18） | [decision-log-da153-slices](decision-log-da153-slices.md) | 三签名 `2836/2847/2876`；删 `put_body_persisting_root`/`delete_key_persisting_root`/`persist_master_root`/`patch_root`；base-tests 18/0/0/0（`50259124431`）、thin-shell 662/0、Ratchet 573（`50259124362`）、mem 151/0/0/0；C11 12 参暂缓 |
| DA209 | T2 ABI #2/#4：`gn_mem_sources` 48B struct、版本 `minor>=6`（2026-12-18） | [decision-log-da153-slices](decision-log-da153-slices.md) | struct `2523-2533`、导出 `2535-2536`；旧 8 参删除；`GN_ABI_VERSION` 仍 `0x0001_0006`；T2 冻结点升 `0x0001_0007`；CI 同上 |
| DA210 | 遗留登记：模板治理/脏分支/W3b/A12/CI 现状（2026-12-18） | [decision-log-da153-slices](decision-log-da153-slices.md) | 3 proxy 无许可头走 manifest 回退；`fix/db-ip-headers` `e177df38` 误提交 patch/bundle、master 未含；W3b 未启动（删除不释放）；A12 缺基线库/语料；Build Ghidra `50269313732` 全绿 |
| DA211 | W3b 裁定：选 A，删除留 Java、A13 部分收口；B 否、C 另立项（2026-12-18） | [decision-log-da153-slices](decision-log-da153-slices.md) | A 不增 `gn_fb_delete_row`、不改 ABI；B 固化「删除不释放」且不修泄漏；C 先做 buffer 释放取证；删除点 `FileBytesAdapterV0.java:163-168`（`:148-157` 为 `refresh`） |
| DA212 | C11 `gn_mem_struct_add_block` 改 request/result 结构体：req 88B / res 16B 带 `size` 前缀、旧 12 参删除、容量不足 `-9` 零副作用（2026-12-18） | [decision-log-da153-slices](decision-log-da153-slices.md) | PR #5 merge `694483cc`（父 `24efd3ac` + `9f46136e`）；`thin-shell-gate` / `mem-regression` 151/0/0/0 / `Build Ghidra` 全绿；`GN_ABI_VERSION` 仍 `0x0001_0006`，T2 冻结点升 `0x0001_0007`（同 DA209）；踩坑＝JDK 24+ `MemoryLayout` VarHandle 需前导 `0L` 偏移坐标；规格偏差如实登记（`gn_bmgr_close` 未 dispose 为 `-3`、表互换仅覆盖 `addr_map_table`） |
| DA213 | LS-5c 签名簇收口：M1/M2/M3 关账、A2/B1/C1/D1 接线裁定、五条出口实测（2026-12-19） | [decision-log-da153-slices](decision-log-da153-slices.md) | PR #6 `b071a782` / #7 `405eeb23` / #8 `ae92e19d` / #9 `bf5db8a8`；两腿 digest `6fbd7611…a434`（`digest.match=true`）、rowCounts `[3,3,3]`、CC id `[2,3,4]`、D1 `kernelFieldKeyPuts` 0/3；`dbdump --verify` 两腿 `RESULT: PASS` 三表各 `count=3`；native 口径 DB 630/46/30（失败集 new=0 gone=0）、SM 1188/1/3（唯一失败 `UnionDBTest#testDeleteMany`，new=0，SM takes 1176+7+1+3+1 重钉）；签名开关仍默认关，翻默认另立单；a/b 翻默认仍为独立单 |
| DA214 | LS-5 余项 R3 解除：二级索引内核句柄跨 undo/redo 失效（native-only）修复（2026-12-19） | [decision-log-da153-slices](decision-log-da153-slices.md) | PR #10 merge `842752c0`（父 `96b58d72` + `43a0bf7a`）；根因＝`reset_tables_on_bmgr`（`btree/engine.rs:418`）undo 置 root `-1`、`gn_bmgr_redo`（`ffi_bmgr.rs:861`）不恢复，`FieldIndexTable.releaseNativeHandles()` 无调用点致句柄挂 `-1`；修复 `IndexTable`/`FieldIndexTable`/`Table` + `UnionDBIndexHandleUndoRedoTest`（+142/4 文件）；红 run `50394966730`（`expected:<3> but was:<0>`）→ 绿 `thin-shell-gate`/`mem-regression` 151/0/0/0/`Build Ghidra` 全绿；native 全量 run `50395109847`：DB 630/46/30（new=0 gone=0）、SM **1189/0/3**（gone=1 `UnionDBTest#testDeleteMany`，用户裁决认可）；ABI/开关默认不变；R4/R5 与各翻默认仍未做 |
| DA215 | LS-5 本轮不翻默认：全局三开关与 a/b/c 三域开关全部保持 `false`，只保留开关代码与证据（2026-12-19） | [decision-log-da153-slices](decision-log-da153-slices.md) | 用户裁决；理由＝双闸下单独翻域开关零行为变化（`NativeTableStorage.java:516-519` 要求三开关同开）、真翻属产品默认行为变更需版本窗口；保留 `nativeTable`/`nativeBufferMgr`/`nativeManaged` 与 `nativeDataTypeRowCodec`/`nativeDataTypeLeafRowCodec`/`nativeDataTypeSignatureRowCodec` 代码、DA213/DA214 证据、DB 630/46/30 与 SM 1189/0/3 基线、五个回归测试；重开条件＝R4/R5 边界实测 + 五维矩阵 + on/off 交替演练；ABI/`.gbf`/默认值均未改 |
| DA216 | LS-8 M0 交付与验证：`RelocationNativeRowSwitch` 默认关/零产品调用点、盘点证据落盘、`--admin` 合并 + scratch PR 复核（2026-12-19） | [decision-log-da153-slices](decision-log-da153-slices.md) | PR #11 因 fork Actions 暂停（16 个 `ls5-*`/`ls5c-*` 临时 workflow `disabled_manually`、核心 5 个 active）0 check，用户授权 `--admin` 合并 `87bbacbd`（树＝head `b4fd8818`）；scratch PR #12 `chore/ls8-m0-verify` 三 check 全绿、`mem-regression` 151/0/0/0、`RelocationNativeRowSwitchTest` **7/7**、`compileJava`/`compileTestJava` 通过，已 close 未合并、分支删除；M0 验证债清零，**7 个用例为准**；`GN_ABI_VERSION` 与开关默认值未改 |
| DA217 | LS-8 M1 npp 预演与 oracle 修正：旧口径 26/6 → 新口径 32/32、`-StoredKeys` 显式开关（2026-12-19） | [decision-log-da153-slices](decision-log-da153-slices.md) | CI 生成 npp 基线 v8.9.9.1（8,594,928 B / `5518AD65…390C`）同库新旧口径对比：旧 26 PASS/6 FAIL → 新 32/32 PASS，六张 `0x34` 的 keyfnv 与 reader 相等，`0x33` 两表 MATCH（13,388 / 4,426）；6 条 FAIL 系 `TableRawDigest` 裸 `StringField` 字节与生产 `IndexField` 存储编码（4 B 前缀+值+pk）不一致，探针 9 表 VERDICT 6 ENCODING/2 MATCH/1 EMPTY、order=0；PR #13 合并 `dc59d232`，`-StoredKeys`/`storedkeys` 显式开关、旧口径默认不变，守卫 `RESULT: PASS tables=22 digests=33 absent=1`；M1 预演完成但不关账（① 未闭、shell32 缺、语料版本待定）；`.gbf` 重建同 19,726,336 B 但 sha 不同，证据只能同文件两腿对拍 |
| DA218 | LS-8 M1 语料 pin（npp v8.9.8.1）与判据修正：33/33 PASS、整文件指纹退出判据（2026-12-19） | [decision-log-da153-slices](decision-log-da153-slices.md) | 语料 pin v8.9.8.1（zip `beddf554…f414` 与官方 checksums 一致、exe 8,546,288 B / `c52c9ed2…b3cf`）；run 50505702741 内容对齐：`Relocations#0` 13,234、`Symbols#0` 11,484、`Comment History#0` 4,399、`BigRefList_20000000003fcfa0` 1,707 键、22 基名→34 索引表、`Symbols#9` 0 行丢弃；旧口径 27 PASS/6 FAIL（同六张 `0x34`）→ 新口径 33/33 PASS、`RESULT: PASS tables=22 digests=34 absent=0`、`KEYFNV_B_VS_A_READER` 33/33、`0x33` 两表 MATCH；本轮 `.gbf` 19,890,176 B/`43d46f57…`/`ABCE02A3…` vs 参考 19,922,944 B/`f6c7a05c…`/`A432278C…`（差 −32,768），`.gbf` 无字节级确定性 ⇒ M1 判据改为表/行数/逐键与逐体 digest，不再用整文件 sha；scratch gate 因沿用旧语料固定串假红，非缺陷；M1 仍不关账（① 缺 shell32） |
| DA219 | LS-6 Function 域 M0 准入补齐：片设计 + 契约 §10.7 草案 + 盘点；六条中 ①⑤ 未闭、M1 不开工（2026-12-20） | [decision-log-da153-slices](decision-log-da153-slices.md) | docs-only，基线 `d125fc99`（首次 `f66379a6`，已 rebase）；新增 `design/l2-slice-function-design.md` 与 `evidence/ls6-m0/20261220-inventory/report.md`；四表全 `0x03`、两索引兄弟 `0x33`；键语义两分（函数两表=symbolID，标签两表=`Table.getKey()`）；标签两表裁定为「惰性建表、建后落盘」留片内；删除级联不迁（归 LS-3/Java）；开关 `nativeFunctionRowCodec` 默认 false、骨架已随 PR #22 落地（`0e1ad113`，产品零调用点）；不钉最终基线（本次 `d125fc99` 实测 DB 638/6/0/30、SM 1196/0/0/4，以 M1 动工前复跑为准） |
| DA220 | DB46 native 残项归零与基线钉正：`:DB:test` 46→0、native 口径 641/0/0/30（2026-12-20） | [decision-log-da153-slices](decision-log-da153-slices.md) | 六批 46→30→23→6→4→2→0（PR #14–#20：`0x35`/`0x7x` 门控 + DA206 开关、主键流折返 repeat-current、`0x37` 门控、interior root 左孩子写错、`modCount`/RC-3/`recordCount`、delete 分隔键）；run `50551039309`/head `861bbfcc`：DB **641/0/0/30**、SM **1196/0/0/3**，`new=0`/`gone=46`；DB 30 skip 既有、SM 3 skip 全 `@Ignore`；批次 4/6 为真实内核缺陷而非口径收敛；基线由 `d125fc99` 的 638/6/0/30、1196/0/0/4 重钉为 `d0665be6` 口径，旧值作历史保留；**不放行 LS-6 M1**（①⑤ 未闭）、LS-8/A12 无关 |
| DA221 | 台账落账：`LS-7` 所有权与 `FromBigRefList_*`、`LS-5d`、双账本、余片去留、A13 签收、技术债顺序与文档债一次清（2026-12-20） | [decision-log-da153-slices](decision-log-da153-slices.md) | docs-only，基线 `fd1732ea`；owner 已批决策 2–9；`LS-7` 动态表所有权选 A（不扩 ABI）、4 类跨域事件统一登记 §9.2.4 一条 T1 例外；Settings 单列 `LS-5d`；`LS-1` 双账本只记片收口（DA202）；A13 签收部分收口默认不翻、W3b 另立单；技术债 DBK-1 → C2 577 → DA184；不改代码/ABI/`.gbf`/开关默认 |
| DA222 | `LS-6` ① npp 腿落账：四表差分对 1 MATCH / 2 EMPTY / 3 absent，① 只剩 shell32 腿（2026-12-20） | [decision-log-da153-slices](decision-log-da153-slices.md) | docs-only，基线 `0326d493`；CI run `50604385648` PASS、pair 退出码 0、artifact `ls6-npp-pair` 10,752,001 B；`Function Data` 两腿各 8,351 行、`keyfnv=34bf8c80711cc210`/`bodyfnv=c4853941df22c443` 相同、`compared=8351`/`diffs=0`，`dbdump --verify` PASS；`Thunk Functions`(+`#0`) 两腿 0 行 EMPTY、标签三表 absent；SUMMARY `tables=6 match=1 empty=2 absent=3 diff=0 presence_diff=0 no_leg=0`；语料 npp v8.9.8.1（exe 8,546,288 B / `c52c9ed2…b3cf`，同 DA218）；**`LS-6` 仍不立项、`M1` 不开工**（① 只剩 shell32 腿）；登记两条环境级事实（发行需自带 `.dll` + `launch.properties` 三属性；交付脚本两处必撞） |
| DA223 | DBK-1 复核落账：`DBIndexedTableTest` 24/24 绿但为「回退下的绿」，原生 `0x35` 能力仍缺（2026-12-20） | [decision-log-da153-slices](decision-log-da153-slices.md) | docs-only，基线 `d9fa33dc`；run `50610549577` success（head `aec566a8`，artifact `dbk1-verify` 13,654 B）；`db.DBIndexedTableTest` tests=24/0/0/0 逐例 PASS；正控 `DBK1_POSITIVE_CONTROL_POINT_QUERIES_DELTA=1` 证明原生 DLL 生效；`DBK1_IS_ROUTABLE_0x35=false`、`UNSUPPORTED_DELTA=1`、`SERVED_ROWS_DELTA=0`、`POINT_QUERIES_DELTA=0`、`FALLBACK_WARNINGS_DELTA=0`，breakdown `key_order_unmapped count=1`；结论＝24/24 绿成立但 `0x35` 仍不可路由（`KeyOrder` 无 `0x35`、`compare_var_keys` 仍字符串序），原生 Binary 索引读仍缺；工具 `tools/dbk1-verify/` + 证据 `evidence/dbk1-verify/20261220/` 入库；债务顺序 DBK-1 已核、下一项 C2 577 |
| DA224 | C2 门禁分母校准：`577` 只作历史口径，现行分母 `928 / 36 文件`（2026-12-20） | [decision-log-da153-slices](decision-log-da153-slices.md) | docs-only，基线 `f22b43db`；`f22b43db` 实跑 `SUMMARY total=929 exempted=1 unexempted=928 files=36 registerEntries=4 staleEntries=3`（`RESULT FAIL`，exit 1，Full ×5 稳定）；Ratchet `new=0 grown=0 stale=0 unexempted=928 baseline=573`（exit 0），基线 `entryCount=573`、计数和 928；历史 `c907167636` 复现 `total=797 exempted=220 unexempted=577 files=5`（与 DA193 一致，Linux 需补 basename shim）；差异归因＝扫描集合 5→36、豁免抵扣 220→1（3 条 stale）、Mode B 拆分；**577 不再作分母**，写法改「577（历史口径，见 DA224）/现行 928」；未改脚本/豁免表/基线/开关默认 |
| DA225 | C2 内核批 B1–B4 落账：门禁绝对数 `928 → 857`，减量按四批 gate-delta 记账；内核组收口在 857（2026-12-20） | [decision-log-da153-slices](decision-log-da153-slices.md) | docs + 按需 workflow，基线 `666f2c2f`；B1 #30 `fe9199b9`（`gn_mem_search_open/step/close`+`gn_mem_get_multibyte`，928→892，基线 573→560）、B2 #33 `e38b7799`（`gn_mem_route_probe`+`gn_mem_set_span_projection`，892→873，删 13 加 9、3 条下调，基线 556）、B3 #34 `f3d7789e`（K02/K03 写侧+`gn_mem_put_multibyte` 单元素 7 参数+`gn_mem_write_probe`，873→859，基线 555）、B4 #35 `666f2c2f`（`gn_mem_struct_fit`，859→857，基线不动）；四批合计 −71，**不得写「146 条已清」**；`cursor-driver` 角色 B1 落地（只覆盖 R1/R2/R3/R7，未标记照旧计债）；`GN_ABI_VERSION` 全程 `0x0001_0006`、append-only；`mem-regression` 每批 151/0/0/0；B3 停 K04 FileBytes 影子 10 条（批准边界，归 `LS-2`）；B4 停 26 条＝12 条 overlay→`LS-2`、3 条 mapped→`LS-2` 待接、2 条 C11 待办、2 条 Code 域→`LS-2`、7 条留壳/归类（逐条点名，无「其他」）；`test.slow` 盲区新增 `slow-subset.yml`（只挂 `workflow_dispatch`、`xvfb-run -a`、不阻断 PR） |
| DA226 | A12 换第二语料（Node.js v22.24.0 win-x64 `node.exe`）与 ① 证据落账：19 表全 MATCH、索引表只到 digest 级、shell32 线 STOP（2026-12-21） | [decision-log-da153-slices](decision-log-da153-slices.md) | docs-only，基线 `9ed69368`；语料 zip 35,732,120 B / `4263b6f7…e3366`、`node.exe` 87,428,936 B / `f691be79…ca825`，均与官方 `SHASUMS256.txt` 一致；run `50663181408` success、artifact `a12-digest-pair` 3,429,490 B（id `17380793743`）；SUMMARY `tables=19 match=19 empty=0 absent=0 diff=0 presence_diff=0 no_leg=0 rows_compared=173323 row_diffs=0`、`RESULT: PASS`，`dbdump --verify` 25 PASS/0 FAIL；**读路径对**（C7 已删 Java 内存实现，`nativeMem=false` 抛 `T1: compatibility mode removed`），纠正「Java 腿导入」口径；行腿 9 张长键表、10 张索引表 `mode=off` 仅 digest 级，**不得写「19 表逐行等价」**；`Relocations` 83,064、`Symbols#0` 79,543、`Comment History#0` 8,886、`Function Data` 64,891，7 张 `BigRefList` 合计 25,368；`.gbf` 170,672,128 B / `f0003351…b260`、ABI `0x10006` ACTIVE；缺口＝索引表无逐行腿、未跑 blender、`-noanalysis` 未对拍 analysis；`A12` 由「暂不排期」改为「已以 `node.exe` 替代完成」 |

| DA227 | `LS-8` `M1` 收口与期间关键更正：`Relocation` 读路径对（两语料）、根同步缺陷（#40）已修、一处口径更正（2026-12-21） | [decision-log-da153-slices](decision-log-da153-slices.md) | docs-only，基线 `828efdd9`（含 PR #41）；`M1-A` #39 `d51b610f`、根同步修复 #40 `693e0171`、`traceFnv` 排除 `LEG` #41 `828efdd9`；npp/node 两腿 trace 0 差异、data-only FNV 两腿同；不改代码/ABI/开关默认/`.gbf` |
| DA228 | `LS-8` `M2` 关账（范围 A：reloc 行写切换 + 计数器）与期间缺陷修复：schema 校验 #45、交付脚本三处 #46、既有失败登记（2026-12-21） | [decision-log-da153-slices](decision-log-da153-slices.md) | docs-only，基线 `49782b91`；`M2` merge `2d755dab`，计数在 `RelocationNativeRowSwitch`（`rowWrites`/`reads`/`nativeDecodes`/`javaDecodes`），`maintenanceWrites`/`fallbackWarnings` 记 "deferred to M3"、不写 0；#45 `5cccbb8b`（2 文件 +126/−1：`Values` 列 `BinaryField` vs 子类 `BinaryCodedField`、`Field.isSameType` 精确类比拒绝、`hasSameSchema` 实例同一性短路 ⇒ 导入成功/重开后写崩；修法类型码相等 + `isAssignableFrom`）；C2 run `50718186783`：node trace 290,778（比较 290,776，差异 0）、npp 46,432（46,430，0）、索引行数==主表 83,109/13,279、`fallbackWarnings=0`、4 oracle `dbdump --verify` 全 PASS/exit 0、db 170,672,128 B / 20,250,624 B，digest 排除 `LEG`/`TRACE-FNV` 后逐字节相等；#46 `49782b91`（2 文件 +18/−8：`currentProgram.startTransaction` 3 处、`sed -E` 剥 ` (GhidraScript)`、`tail -n +2` 跳 `LEG`）；既有失败 `testStalePageMidPageContinuesAtNeighbour`（扁平内存引擎必失败，基线 21/1/0/0 → master 23/1/0/0）；门禁 `declarations=321 exports=321`、`unexempted=857`、Ratchet `baseline=555`、mem 151/0/0/0；CI 两次 Maven 429 属基础设施 |
| DA229 | `LS-8` `M3` 关账（出口取证：两语料 digest 差分对 + 全库掩码行比对 + 两计数断言）与四项门禁、DB/SM 非退化复跑；全片 `M0`–`M3` 关账（2026-12-21） | [decision-log-da153-slices](decision-log-da153-slices.md) | docs-only，基线 `6993cdce`（PR #48 merge `6993cdce`，`ls8/m3`）；#48 5 文件 +602/−4（3 改 2 新：`run-ls8-reloc-m3-pair.sh` +373、`full_db_mask_compare.py` +205、片设计 §4.2.1 +22/−3、DA228 订正 +1、STAGE-INDEX +1/−1），产品 Java/Rust **0 改动**，`db` 层/ABI/开关默认/`M1`/`M2` 四项计数语义/`M2` runner 正则均未动；首轮四项门禁全绿无 429（base-tests 4m50s、build 9m27s、mem-regression 4m39s、thin-shell-gate 2m39s）；出口 run `50734276216` success（job `pair` + `nondegradation`，证据只在 artifact `ls8-m3-pair`/`ls8-m3-nondegradation` 未入仓）：node `pair_exit_node=0`、npp `pair_exit_npp=0`，两语料 main/index digest 全 MATCH，4 次 `dbdump --verify` 全 PASS（`Relocations`/`Relocations#0` 各 `count=83109`/`13279` ×2 腿 exit 0），全库掩码 `MASKED-IDENTICAL tables=114 compared=85`（node）/ `tables=100 compared=71`（npp）其余字段全 0，native 写腿 `maintenanceWrites=171 >= rowWrites=45`、Java 写腿 `maintenanceWrites=0 rowWrites=0 verdict=N/A`（不用 0 冒充通过），`fallbackWarnings` 写/读 × 两腿 4 条全 0；整库指纹不作判据（node 170,672,128 B `2297545e…`/`ed69c0fd…`，npp 20,250,624 B `41b3a371…`/`6b07120b…`），行数 83,109/13,279 = 基线 83,064/13,234 + 构造负载 45；门禁 `declarations=321 exports=321`、`SUMMARY total=906 exempted=1 roleMarked=48 unexempted=857 r8PublicOracle=0 unclassified=0 files=36 registerEntries=4 staleEntries=3 staleRoleMarkers=0`、`RATCHET new=0 grown=0 stale=0 unexempted=857 baseline=555`、mem 151/0/0/0（22 类）；非退化 native 口径 `db-native 643/0/0/30`（53 类）/`sm-native 1205/0/0/4`（136 类），锚点 641/0/0/30、1196/0/0/3，DB +2 = #45 新增两例，SM +9 逐类对上（`RelocationNativeRowWiringTest` +4、`FunctionNativeRowSwitchTest` +4、`RelocationNativeRowSwitchTest` 7→8），+1 skip 为 `SignatureClusterProductWiringDiffTest#productWiringLegsAndNoJvmReadAgree`（不构建 dbdump，Assume）；裁定＝全局口径不按域归因、`maintenanceWrites>=rowWrites` 仅 native 腿、`fallbackWarnings` 6 落点全计断言 0、机制不动（不改 db 层/不新增 API/ABI 不动）、证据走既有 `DB-COUNTERS` 行且 `WIRING-COUNTS` 与 `RelocationNativeRowSwitchTest`「不含这两项」断言原样；残余＝按域归因未做、掩码只套 DA186 Q4=a 的 7 组未扩、证据只在 artifact |
| DA230 | `LS-6` `M1` 关账（Function 域只读取证：两语料两腿逐行相等、六入口 oracle、⑤ 构造负载）与计数口径、三处偏差、工具契约缺陷（2026-12-22） | [decision-log-da153-slices](decision-log-da153-slices.md) | docs-only，基线 `cbda4fe8`；`M1` 期间入库 PR #50–#63（14 个，产品 Java/Rust **0 改动**：`docs/programdb/tools/ls6-m1/` 三件工具 + README）；**裁定＝`fallbackWarnings` 按「native 腿归因、java 腿结构性 0」记**（`NativeIndexFieldIterator` 只在 native L2 index row 开关打开时构造，java 腿无 native 迭代器 ⇒ `servedRows`/`pointQueries`/`maintenanceWrites` 必然 0，`fallbackWarnings` 的 0 是空真值、不作证据不算失败），判据由 native 腿承担：npp `servedRows=10843 pointQueries=18 maintenanceWrites=126 fallbackWarnings=0`、node `servedRows=79120 pointQueries=18 maintenanceWrites=126 fallbackWarnings=0`，两语料 `unsupportedIterators=1`（明确拒绝记账、不并入 `fallbackWarnings`）；两腿逐行相等：npp trace 33,414/33,414、比较行 33,412/33,412 `MATCH`，node 259,574/259,574、比较行 259,572/259,572 `MATCH`，`TRACE-FNV` 逐行重算（`no_derived`/`data_only`）两语料一致；oracle `MATCH digests=1` 两语料、4 份 `dbdump --verify` 全 `exit: 0`；六入口两语料两腿全 `RESULT: PASS`（npp `count=8351 full=8351 points=8351 thunks=8351 tags=8351 tagtable=2`，node `count=64891 … tagtable=2`）；⑤ 构造负载 run `50807690074`：负载后 `Function Tags` 2、`Function Tag Map` 3、`Function Tag Map#0` 3、`Thunk Functions#0` 1，tag-digest/index-digest/payload-manifest/read-trace 四项两腿全 `MATCH`，每腿 3 次 verify `exit: 0`，构造数据带 `LS6M1-CONSTRUCTED`；索引兄弟==主表：负载前 `Thunk Functions` 0/`#0` 0（两语料两腿同）、标签两表与 `#0` **ABSENT**（不折算成 0），负载后 1/1、3/3；K1：`Function Data` 8,351/64,891 行、`Thunk Functions` 1 行，`hits=0`，键全落符号 id 空间且等于函数自身符号 id、非稠密 1..N；计数采样 run `50836325135` 四格原文一致，采样点在 `FunctionReadTrace` 收尾、`println` 只进日志不进 trace；三处偏差＝`DBHandle.saveAs` 改为每腿独立工程副本 + 可写趟末落盘、索引腿走 `TableRawDigest storedkeys` + `dbdump --verify`、§3.3 第 2 行 adapter 方法无调用点且包私有（trace 走 `FunctionManager.getFunctions(true)`，缝隙由 `TableDigest` 覆盖）；工具契约缺陷只记根因六条（行首锚定 grep 失配、`getThunkFunctionIds` 允许 `null` 未接、脚本内 `save` 与 headless 事务锁冲突、oracle 头字段不能带空格、`LEG` 须排除、`ABSENT` 须剥前后缀）；残余＝`M2`/`M3` 未开工、缺陷不修、证据只在 artifact |

| DA231 | `LS-7` `M1` 关账（References 域只读取证：两语料两腿 oracle/verify 一致、动态表实枚举、三处偏差）与工具契约缺陷（2026-12-22） | [decision-log-da153-slices](decision-log-da153-slices.md) | docs-only，基线 `795e89fc`；`M1` 期间入库 PR #65（`5295313e`，9 文件 +1,596/−27：4 件工具 + 5 份文档，产品 Java/Rust **0 改动**）与 #66（`795e89fc`，修 `script_lines()` 剥离顺序——先剥后缀再删尾随空格导致 oracle 行带 ` (GhidraScript)`，首跑原文 `dbdump: oracle line 2 has a field without '=': (GhidraScript)`）；六条判据全 PASS：主表 `FROM REFS`/`TO REFS` npp 32870/`2cd1456fed1c7446`/`f82629b345735a2`、18111/`3f1970d58e41b7d1`/`9f08e5fb32f269a5`，node 396333/`ea8752f74d5dbc77`/`c8346cb42540cdd2`、188331/`5baae8e3f83d1b40`/`69141e068bb66f4e`；动态表按 `dbdump --list` 实枚举 npp 1 张 `BigRefList_20000000003fcfa0`（1707/`5cd27938b9abf84a`/`536171264f5c3a7c`）、node 8 张（7 `BigRefList_*` + `FromBigRefList_fffffffffffffffe`，count 3714/7281/1962/3335/1919/2855/4302/7629）两腿逐表同；`#0` 1/8 张键多重集==主表 `Address` 列编码值多重集、行数==主表（1707；3714/7281/1962/3335/1919/2855/4302/7629），`TableRawDigest -StoredKeys` 两腿同、`dbdump --verify` exit 0；哨兵形态两腿同（npp FROM null=0 / TO null=1 paired=1；node FROM null=1 paired=1 / TO null=7 paired=7，`orphanNull=0 leaked=0`）；四层 digest npp 4 条（main 3+index 1）/ node 18 条（main 10+index 8），每语料 4 份 oracle verify 全 `exit=0`、oracle `MATCH`；read-trace npp 54421/54421（`TRACE-FNV=116b24c88dd89000`）、node 650733/650733（`fd97d24cbdefc79c`）；非退化 native 全量 `:DB:test` 643/0/0/30（锚点 641/0/0/30，+2 takes）、`:SoftwareModeling:test` 1205/0/0/4 首跑（第 4 skip 为 dbdump 默认路径环境问题，暴露后单测 1/0/0/0 PASS ⇒ 等价 1205/0/0/3；锚点 1196/0/0/3，+9 takes），失败集 `new=0 gone=0`；三处偏差＝`nativeReferenceRowCodec` 无产品开关（-D 不生效，两腿真实差异为索引读路径与读入口序列，主表等价由 `TableDigest` vs `dbdump --verify` 承担，不称「两套实现逐行等价」）、native 腿 `servedRows=0` 故 `fallbackWarnings=0` 只记不作证据（trace `pointQueries` npp 1726 / node 33023，`unsupportedIterators=1` 持平 DA230 基线）、probe 对负键表 `FromBigRefList_fffffffffffffffe` 的 `orphan=1` 属 `partnerKey>=0` 守卫瑕疵且 FORM 计数一致（paired=1 orphanNull=0）；机制类契约事实＝headless 日志前缀/后缀须在归一化阶段剥（先删尾随空格再剥后缀）、负键表键守卫不能用 `>=0`；残余＝`M2`/`M3` 未开工、开关骨架未落、探针瑕疵只登记未修、证据在 `build/ls7-m1/evidence` 未入仓 |

| DA-待定-ls6 | `LS-6` 立项与 `M1` 准入订正：① 不折算（`A12` 19 表对拍不得作第二语料腿）、⑤ 构造负载口径、契约 §10.7 定稿、`l2/function` 登记、`M1-A` 工具层（2026-12-21） | [decision-log-da153-slices](decision-log-da153-slices.md) | 分支内编号（首个可用 `DA230` 后由 `DA230` 承接关账；本条仍保留未发号）；docs + 工具，产品零接线；`M1` 已于 2026-12-22 由 `DA230` 关账 |

| DA-待定-ls7-m1 | `LS-7` 立项与 `M1` 准入：五条 owner 裁定（①⑤ 由 `M1` 首轮两语料两腿闭证、契约 §10.8 定稿、§4.2 转正、五入口枚举、交付物并集）+ `M1` 只读取证工具（2026-12-22） | [decision-log-da153-slices](decision-log-da153-slices.md) | 分支内编号（待发号状态已由 `DA231` 承接；`M1` 已于 2026-12-22 由 `DA231` 关账）；docs + 工具，产品 Java/Rust **0 改动**；新增 `docs/programdb/tools/ls7-m1/` 4 文件（`ReferencesReadTrace.java`/`ReferencesInvariantProbe.java`/`run-ls7-references-pair.sh`/`README.md`）；两语料两腿已由 `DA231` 取证 PASS；静态校验 `bash -n`、内嵌 Python `py_compile`、Java 括号与 API 签名核对；登记两处如实偏差（`nativeReferenceRowCodec` 尚无产品开关 ⇒ 两腿只差索引读路径、行等价由 `TableDigest` vs `dbdump --verify` 承担；`COUNTERS`/`RESULT` 按 DA230 口径不参与比对） |

> **索引漂移登记（2026-12-14）**：本表缺 `DA161`–`DA170` 十行（正文已在 `decision-log-da120-152-slices.md`）。本轮只补 `DA171`–`DA173`，未代为回填前十条；回填由 owner 决定是否另立单。

## 编号空洞与预留

- **DA0–DA24**（ProgramDB 路线之外）：`DA0`–`DA10`、`DA18`–`DA21`、`DA23` 在 `docs/disassembly/decision-log.md`；`DA11`–`DA17`、`DA22`、`DA24` 散在 `docs/disassembly/review/HARDENING-REPORT.md`、`docs/disassembly/E2E-VALIDATION.md`、`docs/programdb/design/decision-input.md` 与 `docs/programdb/stage0-acceptance.md`。
- **DA75/DA76/DA77**：`DA74` 内的 `###` 子节；**DA83**：`DA82` 内的 `###` 子节；**DA99**：`DA100` 内的 `###` 子节。均未升为独立条目，引用时直接用该 DA 号。
- **DA98**：无正文条目，仅编号占用登记。
- **DA153**：已兑现（2026-12-13）——`L1` G6 门禁口径漂移订正条，落于末分片 `decision-log-da120-152-slices.md` 尾部。原预留登记见 `tools/run-l1-btree-g6.ps1:192` 注释（迁移前单文件为 `decision-log.md` 旧版，本索引存根 2026-12-13 记录）。
- **未发号条目（7 条）**：`DA-待定（LS-4 M1 收口验收）`、`DA-待定（计数器快路径）`、`DA-待定-ls2b`、`DA-待定-ls7`（`LS-7` `M0`，2026-12-20；已由 `DA231` 关账）、`DA-待定-ls5d`（`LS-5d` `M0`，2026-12-21）、`DA-待定-ls6`（`LS-6` 立项与 `M1` 准入订正，2026-12-21，正文在 `decision-log-da153-slices.md`；收号自检：最大正式号 `DA231`（2026-12-22 `LS-7` `M1` 关账单），首个可用 `DA232`）、`DA-待定-ls7-m1`（`LS-7` 立项与 `M1` 准入五条裁定 + `M1` 工具，2026-12-22，正文同分片尾部；已由 `DA231` 关账）。因 DA153 已被预留，本次迁移不发号，原文保留在 DA92–DA119 分片的原位置；`DA-待定-ls7`/`DA-待定-ls5d`/`DA-待定-ls6`/`DA-待定-ls7-m1` 追加在 `decision-log-da153-slices.md` 尾部；发号由 master 按既有规则另行处理。

## 新增条目规则

- 只在 master 上发号（`STAGE-INDEX.md` §6.1 规则 1）；分支内用 `DA-待定-<片>`，合入时统一发号。
- 追加到当前末分片（`decision-log-da120-152-slices.md`）；该分片超过约 1600 行时再切新分片（如 `decision-log-da154-*.md` 顺延）。DA153 本身仍归 DA65 漂移订正条，已追加在该末分片尾部（2026-12-13）。
- 标题格式不变：`## DAxxx <标题>（YYYY-MM-DD）`，以保证锚点稳定。
- 正文建议瘦身模板：背景（≤5 行）→ 决定 → 证据（只给链接，不内嵌全量数据）→ 未决项；实测长报告放 `evidence/`，条目只留结论与指针。

## 迁移说明（2026-12-13，方案 B）

- 来源：单文件 `decision-log.md`（4955 行，DA25–DA152 共 124 个 `## DA` 标题，含 2 组重复）。
- 去重：DA139 文首/文末副本逐字相同，只保留文末顺排副本；DA138 保留文末完整版，文首压缩版独有的「状态订正（DA139）」引用块已合并到保留副本末尾。除此之外，正文逐字搬运；分片间 `---` 分隔符已归一化。
- 排序：全文按 DA 号升序（原有三段逆序插段已拉平）；3 条未发号条目保留在数值邻位。
- 行号引用：条目内历史 `decision-log.md:<行号>` 自引用共改写 21 处（完整式 13 处、裸行号式 8 处），改写为 DA 号引用并保留旧行号备查（形如 `DA64（旧 decision-log.md:1361）`）。历史 dated 记录中的行号引用不回改，其行号指迁移前版本（见 git 历史 `ffa577ccbbb4a235439dca14872f2a7fd8ff371a`）。
- 核验：迁移脚本 `tools/refactor-decision-log-20261213.py` 在写入后逐条回读分片并与预期条目文本做多重集比对（122 条编号条目 + 3 条未发号条目，无丢失、无重复号）；脚本同时打印各分片条目数与号段范围。
- 同目录分片：分片放在与索引同一目录，正文中的裸相对路径（`evidence/`、`design/`、`tools/`）无需改写即可继续解析。
