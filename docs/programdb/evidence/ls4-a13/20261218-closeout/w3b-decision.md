# W3b 决策对比：FileBytes 删除路径（2026-12-18）

基线：master `a06f6adefbd0218d127cf26eb4b88ec2afabbbea`（已 fetch 核对）。
性质：纯文档，只读代码，不写实现、不改仓库。

## 0. 坐标校正（先看）

任务给出的 W3a 坐标 `FileBytesAdapterV0.java:148-157` 在本基线上对应的是 `refresh()` 的收尾与 `refreshFileBytesAfterNativeWrite()`，不是删除方法：

- `:148-151`：`refresh()` 对已消失记录做 `invalidate()`；
- `:155-160`：`refreshFileBytesAfterNativeWrite()`；
- **真正的 `deleteFileBytes` 在 `:163-168`**。

```java
162  @Override
163  boolean deleteFileBytes(FileBytes fileBytes) throws IOException {
164      if (fileBytesList.remove(fileBytes)) {
165          table.deleteRecord(fileBytes.getId());
166          NativeWriteCounters.recordDelete();
167          fileBytes.invalidate();
168          return true;
169      }
170      return false;
171  }
```

结论不变：删除只做“移出列表 + 删表行 + 计数 + invalidate”，没有 buffer 释放。`FileBytes.java:271-273` 的 `invalidate()` 只置 `invalid=true`；`DBBuffer.java:268-272` 的 `delete()` 才调用 `buf.delete()`，但删除路径没有调用它。

## 1. 已验证事实（静态）

| 事实 | 证据 |
|---|---|
| 删除只删行，不释放两条链 | `FileBytesAdapterV0.java:163-168`（`table.deleteRecord` + `invalidate`） |
| `invalidate` 只置标志 | `FileBytes.java:271-273` |
| `DBBuffer.delete()` 才会释放底层 DataBuffer | `DBBuffer.java:264-272` |
| `FileBytes` 持有 original/layered 两个 `DBBuffer[]` | `FileBytes.java:62-73` |
| layered 链由 `handle.createBuffer(original)` 创建 | `FileBytesAdapterV0.java:181-186` |
| `BufferMgr` 同时有 `releaseBuffer` 与 `deleteBuffer` 两套语义 | `BufferMgr.java:898`、`:1134` |
| W0 规格默认“不释放则不下沉”，W3b 只删行、release 另立 DA | `ls4/a13-spec.md:116-127`、`:435-445` |

**未验证**：

- 保存/关闭/重开之后，这些未释放的 DataBuffer 是否仍持久保留；
- 除 `FileBytes.originalBuffers`/`layeredBuffers` 外，是否还有 `MemoryBlock`、缓存或其他对象持有同一 buffer id；
- 长时间 create/delete 循环的实际增长曲线（W3a 只做了静态判定）。

## 2. 三条路线对比

| 维度 | A：保持 Java 删除，A13 记“部分收口” | B：接受“删除不释放”，只下沉删行 | C：先修释放，再下沉 |
|---|---|---|---|
| 改动面 | 0 行代码；只改 A13 台账/STAGE-INDEX | 新增 `gn_fb_delete_row`（append-only）；Rust 删行、Java 适配器分支、测试；ABI 版本可不变 | 先改 buffer 生命周期（释放/引用计数/所有权），再谈删行下沉；ABI、Java、Rust、事务/undo 全动 |
| 能修什么 | 不修泄漏；保持现状语义 | 删除行写入内核，W1/W2/W3b 路径一致；**不修泄漏** | 可能真正回收 original/layered DataBuffer；同时保持删行下沉 |
| 不能修什么 | buffer 仍不释放；A13 删除子项永久留 Java | buffer 仍不释放；等于把“删除不释放”固化进内核契约 | 不能只靠“删行”完成；需要证明无其他持有者，否则 use-after-free |
| 风险 | 会话内泄漏；重复 create/delete 累积；保存后是否持久未知 | 低代码风险，但**语义风险高**：以后修释放要改已冻结的删除契约；可能让“泄漏”看起来像设计 | 高风险：跨 buffer/row 两域、事务/undo、保存/重开、并发持有者；超出 A13 |
| 验证成本 | 0；只需确认现状 | 中：native 删行、缺失键、开关 off/on、undo/redo、base-tests 新计数 | 高：需先做上游 buffer 生命周期取证 + 长跑/保存重开/失败回滚测试 |
| 对 T1 影响 | T1 薄壳保留一个 Java 删除方法；A13 不能宣称完成 | 薄壳少一个写方法，但删除语义仍不完整；T1 可接受但债务显性化 | T1 会更干净，但工期与风险显著增加；不适合作为 A13 收尾 |
| 对 T2 影响 | T2 前仍需面对 buffer 泄漏；不阻塞 T2 主链 | 泄漏仍在；T2 资源生命周期仍有洞 | 若做成，T2 的 buffer 生命周期更完整；但应由独立 DA 管理，不应塞进 A13 |
| 与 W0 规格关系 | 符合“W3a 不释放则默认不下沉” | 只有用户明确接受“删除不释放”并签字才允许；W3b 仅删行 | 超出 W0 的 W3b 范围；W0 明确“release 另立 DA” |

## 3. A 路线：保持 Java 删除

**现状**

- `deleteFileBytes` 留在 `FileBytesAdapterV0`，仍走 `table.deleteRecord` + `fileBytes.invalidate()`；
- A13 的 W1/W2 已下沉，W3b 不启动；台账写“部分收口/删除未下沉”。

**风险**

1. **会话内泄漏**：`originalBuffers`/`layeredBuffers` 的 DataBuffer 不释放；重复 create/delete 会在 `BufferMgr`/`dataBufferIdTable` 累积。
2. **保存后行为未知**：未做 save/reopen 实测，不能断言“保存后仍保留”或“关闭即回收”。
3. **债务长期化**：A13 永远差一个删除子项；但这是显式债务，不是隐藏错误。

**改动面**：0 行代码；只改 DA/STAGE-INDEX 表述。

**验证成本**：0；可选做一次 create/delete 长跑观测，但不是本路线必需。

**结论**：风险最低、最诚实；缺点是泄漏不修、A13 不能宣称完成。

## 4. B 路线：接受“删除不释放”，只下沉删行

**范围（建议形态，仅供拍板，不是实现单）**

- 新导出（append-only）：
  ```c
  int32_t gn_fb_delete_row(gn_handle h, int32_t table_id, int64_t key,
                           int32_t *out_deleted);
  ```
  `out_deleted`：1=删掉，0=键不存在；返回 `0` 成功，`-4` 坏参，`-100/-102` 坏句柄/ABI，`-15` 非法键（沿用 DA208 的 `-12..-15` 体系，不新增码）。
- Rust：`file_bytes_row.rs` 增加删行；`btree/table.rs` 加 delete wrapper；失败回滚与 W1/W2 一致。
- Java：`NativeA13Write.deleteFileBytes` 或 `NativeTableStorage.deleteRow`；`FileBytesAdapterV0.deleteFileBytes` 在开关开启时调 native，`fileBytesList.remove`/`invalidate` 仍 Java。
- 测试：native 删行、缺失键返回 0、开关 off/on 行为一致、undo/redo、删除后 `getFileBytes` 不可见；base-tests 计数相应增加。
- ABI：append-only，`GN_ABI_VERSION` 可保持 `0x0001_0006`；若同时改签名才按 DA209 策略处理。

**能修什么**

- 删除行写入内核，W1/W2/W3b 的 row 路径一致；
- 不再依赖 Java 的 `table.deleteRecord` 做行删除；
- 删除失败/缺失键有明确返回值。

**不能修什么**

- `originalBuffers`/`layeredBuffers` 仍不释放；泄漏原样保留；
- 若未来要修释放，必须改已下沉的删除契约或在其上再加一层，复杂度不会更低。

**风险**

- 语义固化：一旦把“删除不释放”写进内核契约，后续修释放需要新 DA 并兼容旧行为；
- 事务/undo：删行与 buffer 生命周期分离，undo 恢复行时 buffer 可能已被外部释放（若未来引入释放）；
- 测试容易“只测行消失”，漏掉资源增长。

**验证成本**：中。除常规单测/对拍外，应加一条“删除后行不可见、buffer 计数不变”的显式断言，避免把泄漏误判为已修。

**与 W0 的关系**：W0 默认“不释放则不下沉”；只有用户明确接受“删除不释放缓冲”的语义并签字，B 才允许启动（`ls4/a13-spec.md:125-127`）。

## 5. C 路线：先修释放，再下沉

**为什么超出 A13**

A13 是“行写下沉”，buffer 生命周期属于存储管理层语义。C 要回答的是“谁拥有 original/layered DataBuffer、何时可以安全释放”，不是“怎么删一行”。至少要动：

- `FileBytes` 的两个 `DBBuffer[]` 所有权；
- `BufferMgr.releaseBuffer`/`deleteBuffer` 的调用时机；
- 删除与 undo/redo、保存/重开、事务回滚的交互；
- 可能还有其他持有者（MemoryBlock、缓存、临时视图）。

**前置证据（缺一不可）**

1. 枚举所有持有同一 buffer id 的对象，证明删除时没有其他 live reference；或引入引用计数。
2. 明确 `DBBuffer.delete()` 与 `BufferMgr.releaseBuffer()` 的语义差异：delete 是删除底层 DataBuffer，release 是归还池；不能混用。
3. 给出删除顺序：先删行还是先释放 buffer；任一步失败如何回滚。
4. 保存/关闭/重开后的 buffer 状态基线（当前未知）。
5. 长跑 create/delete 的分配计数曲线，证明释放后不再增长。
6. undo/redo 恢复 FileBytes 时 buffer 是否可重建/重新分配。

**风险**：高。释放早了会 use-after-free；释放晚了等于没修；跨事务/undo 容易产生悬挂 id。

**验证成本**：高。需要上游语义取证 + 原生/Java 双侧测试 + 保存重开 + 长跑；不适合作为 A13 的收尾动作。

**结论**：C 是独立 DA（buffer 生命周期），不是 W3b 的第三个选项；应先立项取证，再决定是否下沉。

## 6. 推荐（不替用户拍板）

**推荐 A 作为本轮默认，B 仅在明确签字后启动，C 另立 DA。**

依据：

1. W3a 已证明“删除不释放”；W0 规格明确默认不下沉（`ls4/a13-spec.md:125-127`）。
2. B 不能修泄漏，只会把“删除不释放”固化成内核契约；收益是路径一致性，代价是未来修释放更贵。
3. C 的收益最大，但需要 buffer 所有权/引用计数/保存重开证据，明显超出 A13；现在做会把一个行写收尾变成存储层改造。
4. A 的唯一代价是 A13 记“部分收口”，但这是事实，不是隐藏缺陷；T2 前仍可在独立 DA 中处理 buffer 生命周期。

**需要用户拍板的点**

- 是否接受 A：A13 删除子项永久留 Java，台账记“部分收口”；
- 是否接受 B：明确接受“删除不释放缓冲”，并同意 W3b 只删行、release 另立 DA；
- 是否为 C 立项：先做 buffer 所有权取证，再决定是否修释放并下沉。

## 7. 证据索引

- `Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/mem/FileBytesAdapterV0.java:163-168`（删除方法）
- `.../FileBytesAdapterV0.java:181-186`（layered buffer 创建）
- `.../FileBytes.java:62-73`（original/layered 两个 `DBBuffer[]`）
- `.../FileBytes.java:271-273`（`invalidate` 只置标志）
- `Ghidra/Framework/DB/src/main/java/db/DBBuffer.java:264-272`（`delete()` 才释放底层）
- `Ghidra/Framework/DB/src/main/java/db/buffers/BufferMgr.java:898`（`releaseBuffer`）、`:1134`（`deleteBuffer`）
- `docs/programdb/design/l2-slice-index-filebytes.md:181-186`（删除不释放的既有债务）
- `ls4/a13-spec.md:116-127`、`:435-445`（W3b 范围与入口/出口判据）
