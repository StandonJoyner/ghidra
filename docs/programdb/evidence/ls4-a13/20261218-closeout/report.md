# LS-4 A13 收口证据（2026-12-18）

- master 基线：`0f300c92bb477a9ab1955f45d6995921448ff01d`
- A13 分支：`ls4/a13-integration` @ `055008523de7d00c1d18ef1035ef79bd04ffc93b`
- 性质：W5 收口证据；记录合入事实、ABI、门禁读数与 W3a 结论；不含代码改动

## 1. 合入事实

| 项 | 值 |
|---|---|
| PR | #1 |
| merge commit | `0f300c92bb477a9ab1955f45d6995921448ff01d` |
| 父提交 1 | `52d63c3f88ca008dd060df9e542a61b9e44fb0e9`（master） |
| 父提交 2 | `055008523de7d00c1d18ef1035ef79bd04ffc93b`（`ls4/a13-integration` tip） |
| 分支是否保留 | 是，保留在 `05500852` |
| W1 合并提交 | `94a3cb6e`（`ls4/w1-addressmap` → `ls4/a13-integration`） |
| W2 合并提交 | `3b87383e`（`ls4/w2-filebytes` → `ls4/a13-integration`） |

复核：`git cat-file -p 0f300c92` 显示两个父提交；`git log --oneline 05500852` 可见下述提交链。

## 2. A13 提交链

| 提交 | 内容 |
|---|---|
| `1846336b` | W1：`ADDRESS MAP` V1 行写下沉到 `nativeA13Write` 开关之后 |
| `f85aa290` | W2：File Bytes 创建差分/拒绝测试与接线 |
| `26e2b546` | fmt：`db` 模块声明排序 |
| `66672632` | W2 修复：行校验前清零 append 输出 |
| `05500852` | Scope-B 基线刷新：`FileBytesAdapterV0.createFileBytes` R1×1 |

## 3. ABI 与开关

| 项 | 结论 | 依据 |
|---|---|---|
| `GN_ABI_VERSION` | 仍为 `0x0001_0006`，**未 bump** | `native/ghidra-native/src/lib.rs:64` |
| 新增导出 | `gn_addr_map_put_entries`、`gn_addr_map_append_entry`、`gn_fb_append_row`，append-only | `native/ghidra-native/include/ghidra_native_db.h:2776,2785,2812` |
| 既有 struct/导出/错误码 | 未改 | 同上；C11/DA192 append-only 先例 |
| 开关 | `ghidra.db.nativeA13Write.enabled`，默认 `false` | `Ghidra/Framework/DB/src/main/java/db/NativeA13Write.java:50-62` |
| 开关开但原生不可用 | 抛 `UnsupportedOperationException`，不静默回退 | `NativeA13Write.java:157` |

## 4. CI 读数（PR 与 master 各一轮）

| 轮次 | run id | 结果 | 关键读数 |
|---|---|---|---|
| PR #13 | `50234436947` | success | `proxygen --check` drift=0；ScopeA 0；生成物零容忍 PASS；Ratchet `new=0 grown=0 stale=0 unexempted=928 baseline=573`；R8 PASS；`cargo test --offline --lib` 662 passed / 0 failed |
| master #14 | `50235686940` | success | Ratchet 同上；`mem-regression` 151/0/0/0 |
| `Build Ghidra` #48 | `-` | failure | 既有 `:DB:ip`（`SymbolRowDump.java` / `IndexStreamTiming.java` 缺 IP 头），与 A13 无关 |
| `Build Ghidra` #49 | `-` | failure | 同上 |

门禁基线：`docs/programdb/tools/thin-shell-baseline.json` `entryCount=573`（`05500852` 已把 `FileBytesAdapterV0.java|createFileBytes|R1` 入账）。

## 5. W3a 结论

- `FileBytesAdapterV0.deleteFileBytes`（merge 树 `:163-171`）只做 `fileBytesList.remove`、`table.deleteRecord`、`NativeWriteCounters.recordDelete`、`fileBytes.invalidate`。
- 该路径不调用 `DBBuffer.delete()`（`DBBuffer.java:268-272` 的释放 API），也不调用 `BufferMgr.releaseBuffer()`。
- 因此删除后 original/layered 两条链的 buffer 不回收；W3b 未启动，删除路径仍走 Java。
- 该行为是上游既有语义，不是 A13 引入；A13 未把删除下沉。

## 6. 残余与解除条件

| 项 | 状态 | 解除条件 |
|---|---|---|
| W1/W2 写侧下沉 | 已合入 `0f300c92` | 已达成 |
| W3b 删除下沉 | 未启动 | ① 用户接受“删除不释放”并签字（只下沉删行）；或 ② 另立 DA 修缓冲释放并取证后再下沉 |
| 默认产品路径 | 开关默认 `false`，仍走 Java | 两语料写后读回/对拍证据齐 + 用户批准 → 灰度翻 `true`；异常时 `-Dghidra.db.nativeA13Write.enabled=false` 退回 Java |
| A13 片级关闭 | **部分收口/阻塞** | W3b 决策 + 开关灰度结论 + CI 无新增失败 + 用户签收 |
| `Build Ghidra :DB:ip` | 既有失败 | 另行跟踪；不因 A13 解除 |

## 7. 复核方式与边界

```bash
git cat-file -p 0f300c92
git log --oneline 05500852
git show 0f300c92:native/ghidra-native/src/lib.rs | sed -n '64p'
git show 0f300c92:native/ghidra-native/include/ghidra_native_db.h | grep -n 'gn_addr_map_put_entries\|gn_addr_map_append_entry\|gn_fb_append_row'
git show 0f300c92:Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/mem/FileBytesAdapterV0.java | sed -n '163,171p'
```

- 本沙箱未复跑 CI、未跑 pwsh/JDK/Gradle；CI 读数按给定 run id 记录，静态事实（merge 父提交、ABI、开关、基线计数、删除路径）已在 `0f300c92` 树上核对。
