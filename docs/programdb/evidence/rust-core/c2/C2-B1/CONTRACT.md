# C2 B1（DA199）证据契约：K06 搜索 + K07 多字节

- 任务：C2 内核批 B1，落地两个已批未实现的 downcall；簇 K06（21 条）+ K07（18 条）
- 基线：`master 87ba47e77fcefd43707068671f857ae99137022f`；分支 `c2/b1`
- 设计定稿：`/trae/shared/agv2_b1c825bb5f69603613df9ac18fdb9add0043814d/c2-b1/DESIGN.md`（先定稿，后实现）
- ABI：append-only；`GN_ABI_VERSION` 仍 `0x0001_0006`；既有结构/错误码/开关默认值零改动
- 交付报告：`/trae/shared/agv2_b1c825bb5f69603613df9ac18fdb9add0043814d/c2-b1/REPORT.md`

## 改动的符号（4 个新导出）

| 导出 | 作用 | 新结构 |
|---|---|---|
| `gn_mem_search_open` | 开一个字节搜索游标 | `gn_mem_search_range`（24B/8） |
| `gn_mem_search_step` | 按预算走一段候选地址 | `gn_mem_search_step_res`（24B/8） |
| `gn_mem_search_close` | 归还游标（幂等） | — |
| `gn_mem_get_multibyte` | 2/4/8 字节、双端序的跨块多字节读 | `gn_mem_multibyte_res`（24B/8） |

## 证据索引

| 文件 | 内容 | 结果 |
|---|---|---|
| `cargo-test-baseline.log` | 基线 `cargo test`（musl + rust-lld） | 992 passed / 0 failed |
| `cargo-test-after.log` | 分支 `cargo test` 全量 | 1018 passed / 0 failed（+9 引擎单测、+17 集成例） |
| `EQUIVALENCE.md` | 17 个集成例 + 9 个单测的两侧对拍表 | 命中地址/步数/跳过/元素值/短读/错误码全一致 |
| `gate-baseline.log` / `gate-after.log` / `gate-after-full.log` | `check-thin-shell.ps1` Full 前后 | 928 → 939（cluster 减 36，新接线加 47） |
| `gate-delta.txt` | 按 (file:owner:rule) 的逐条增减 | 见 REPORT §4 |
| `header-exports-baseline.log` / `header-exports-after.log` | `check-header-exports.ps1` | 311=311 → 315=315 PASS |
| `javac-syntax-check.log` | 两个 Java 文件的隔离 javac 21 语法检查 | 688/112 个错误全部是"找不到符号/包不存在"，**无语法错** |

## 未验证（如实标注）

1. **Java 未编译、未跑单测**：沙箱无 JDK 25 / Gradle / 依赖（`fetchDependencies` 需要大量网络与原生工具链）。只做了隔离 `javac 21` 语法检查，类型闭包未解析。
2. **`.so` 未构建**：沙箱无 glibc 链接器（`cargo check` 可跑；测试用 `x86_64-unknown-linux-musl` + `rust-lld` 自包含链接）。原生库需由 CI `cargo build --release` / Gradle `buildNatives` 产出。
3. **门禁 Ratchet 模式未跑**：新增 owner 键（`searchNativeBody` 等）必然与旧基线不同；baseline 刷新属 owner 权限，本轮**未改** `docs/programdb/tools/c2-gate/*.json`。
4. **`cursor-driver` 门禁角色仍缺失**（DA199 前置条件）：`searchNativeBody` 的 `while (!monitor.isCancelled())` 与编组循环被 R2 计入，需 owner 在 C9 脚本登记角色后由人工判定。

## 复现命令

```bash
# Rust（沙箱可用）
cd native/ghidra-native
LLD=$(ls ~/.rustup/toolchains/*/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld)
RUSTFLAGS="-C linker=$LLD -C link-self-contained=yes" \
  cargo test --target x86_64-unknown-linux-musl

# 门禁 / 头文件对账（需要 pwsh 7）
pwsh -File docs/programdb/tools/check-thin-shell.ps1
pwsh -File docs/programdb/tools/check-header-exports.ps1

# Java（需 JDK 25 + Gradle，本轮未执行）
gradle :SoftwareModeling:test --tests '*MemoryManagerTest*'
```
