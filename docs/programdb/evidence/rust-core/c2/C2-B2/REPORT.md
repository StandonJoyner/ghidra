# C2 内核批 B2 报告（K01 读路由 38 + K05 span key 2）

- 基线：`master fe9199b9`（B1 合并提交）
- 交付分支：`c2/b2`
- 范围：`c2-232/clusters/K01.tsv`（38 条）+ `K05.tsv`（2 条）= 40
- 落地形状：`gn_mem_route_probe`（读路由四分法）+ `gn_mem_set_span_projection`（K05，比 triage 的
  `gn_mem_set_span_lengths` 更小，理由见 DESIGN §5）
- 硬约束：append-only；`GN_ABI_VERSION` 仍 `0x0001_0006`；不动开关默认；不碰 B3/B4 与
  K09/K10/K11/K12；不改既有结构布局/错误码/签名

## 1. 结果一览

| 项 | 基线 | 本批 | 判定 |
|---|---|---|---|
| 门禁 `unexempted`（Full） | 892 | **873** | ≤ 892 ✅（预期 852，差 19 的构成见 §4） |
| 门禁 `roleMarked` / `staleRoleMarkers` | 48 / 0 | **48 / 0** | 本批新增标记 0 条 ✅ |
| `check-header-exports` | 315=315 | **317=317** | PASS |
| `cargo test`（musl 自包含链接） | 28 suites / 979 passed / 0 failed | **36 suites / 1036 passed / 0 failed** | 全绿 ✅（+8 suite / +57 用例） |
| `cargo fmt --check` | — | 退出码 0 | ✅（CI 首轮 7 处已修，见 §10） |
| Ratchet（基线未刷新） | — | `new=9 grown=0 stale=13`（baseline 560） | 见 §6 |
| Java 编译 / Java 单测 / `.so` | — | **未执行**（本沙箱无 JDK/Gradle/glibc 链接器） | 交 CI，见 §7 |

## 2. ABI 面

新增 2 个导出 + 1 个结构体，全部追加在 `include/ghidra_native_db.h` 末尾：

```c
int32_t gn_mem_route_probe(gn_handle bm, int32_t block_id, int64_t offset, int64_t len,
                           uint32_t *out_status, int64_t *out_span_end);
int32_t gn_mem_set_span_projection(gn_handle bm, int32_t block_id, uint32_t space_id,
                                   int64_t base_offset, uint32_t can_read, uint32_t can_write,
                                   uint32_t can_execute, gn_mem_span_res *out);
```

- 状态常量 5（`GN_MEM_ROUTE_*`）+ 3（`GN_MEM_SPAN_*`）+ `GN_MEM_SPAN_SIZE`；结构
  `gn_mem_span_res` 24B/8，`_Static_assert`/`static_assert` 各 4 条。
- 既有 `gn_mem_set_block_addr` / `gn_mem_set_span_keys` 原样保留（Java 侧不再调用）。
- 完整契约见 `CONTRACT.md`。

## 3. 改动统计

| 文件 | +/- | 内容 |
|---|---|---|
| `native/ghidra-native/src/db/ffi_mem.rs` | +431 / −31 | `route_probe`（判定四分法 + 判决顺序 + 两条 `plan_spans` 复判）、`set_span_projection`（key 派生 + 原子落库）、抽 `mapped_span_covered` / `file_bytes_layer_covered` 两个 helper 供 `plan_spans` 与 probe 共用 |
| `native/ghidra-native/include/ghidra_native_db.h` | +101 / −0 | 上面 2 个导出 + 1 结构 + 常量 + 断言 |
| `native/ghidra-native/src/db/address_map.rs` | +8 / −0 | `Store::space_type(rank)` 公开访问器（供投影构建与 Java `describe(addr)` 同形的 `AddrDesc`） |
| `native/ghidra-native/tests/mem_route_projection_no_jvm.rs` | 新增 16 用例 | 路由四分法 + 判决顺序 + 边界 + 拒绝路径；key 区间对 `gn_addr_map_encode` 对拍 |
| `Ghidra/Framework/DB/src/main/java/db/NativeMemoryView.java` | +98 / −0 | 2 个 `MethodHandle` + Bind、`routeProbe`、`setSpanProjection`（`gn_mem_span_res` 24B/8） |
| `Ghidra/Framework/SoftwareModeling/.../MemoryBlockDBBase.java` | +207 / −133 | `probeRoute` / `imageFailure` / `routeFailure` / `readFault` / `walkByte` / `walkInto`；`getByteBody`/`getBytesBody` 改状态分发；删 `isNativeReadAvailable` / `canRouteToNative`；`readNative` 收窄；`pushNativeProjectionKeys` 改单一调用 |

## 4. 逐簇减少条数

### K01（38 条）：**24 条消失**，14 条残留

消失（按 owner）：

| owner | 条数 | 去处 |
|---|---|---|
| `getByte` | 3 | 判定 → `gn_mem_route_probe`；`getByteBody` 只剩状态分发（0 命中） |
| `getBytes` | 4 | 同上 + `while` 遍历搬进 `walkInto`（仍算 1 条，见残留） |
| `isNativeReadAvailable` | 5 | 方法删除，语义并入 `probeRoute` 的块级两道闸 |
| `canRouteToNative` | 8 | 方法删除，逐子块判定进内核 |
| `readNative` | 5 | 只剩 `getInto` + `nativeOutcome` + 失败文案 |

残留 14 条（**全部与路由判定无关**，逐条原因）：

| 条数 | 位置 | 为什么不在本批 |
|---|---|---|
| 2 | `getBytesBody` 的 `off < 0 \|\| off + len > b.length` / `offset < 0 \|\| offset >= length` | 纯边界检查；R1 因 `||` 无法归类（门禁规则校准是 `c2-gate` 方案 A 的事，不在本批范围） |
| 3 | `indexOfSubBlockAt` | `getSubBlock` 的二分缓存；路由已不用它，但写路径与 `getBuffer` 仍在用 |
| 2 | `touchesUninitialized` | 在 `storeSingleBlockNative`（**写侧**，B3 范围；K01 清单按 owner 收进来的） |
| 2 | `getBlockOffset` | 地址→块内偏移的纯 Java 换算（同 space 判定 + 边界），无原生决策 |
| 1 | `getSubBlock` | `lastSubBlock` 单元素缓存的命中判定 |
| 1 | `findBlock` | 子块二分/线性的 `block.contains(offset)` |
| 2 | `getBuffer` | Java 侧 `DBBuffer` 提取 |
| 1 | `readNative` 的 `if (hasMappedSubBlocks())` | `-12` 时 mapped 块仍须显式失败（C5d），这条分支必须留在壳里 |

### K05（2 条）：**2 条全消失**

`int perm = (isRead() ? 1 : 0) | ...` 与 `for (int i = 0; i < subs.length; i++)` 都不再存在：
perm 由三个布尔在内核合成，key 由内核用镜像里的 span 长度派生。`pushNativeProjectionKeys`
从 5 命中降到 1（只剩签名行的类型提及）。

### 净账

- 删除 35 条命中（`isNativeReadAvailable` 6、`canRouteToNative` 7、`readNative` 10、
  `getByteBody` 3、`getBytesBody` 4、`pushNativeProjectionKeys` 4，按 owner 表合计 35）；
- 新增 16 条命中（`probeRoute` 8、`imageFailure` 2、`readFault` 2、`routeFailure` 2、`walkInto` 1、
  `pushNativeProjectionKeys` 1）；逐条见 `gate-delta.txt` 的 `NEW HITS`；
- **892 → 873（−19）**。

差 19 的来源一句话：本批把 40 条里**属于路由判定的 24 条 + K05 的 2 条**全部消掉，但"判定搬走了、
壳还得把镜像挂上、把状态翻成产品文案"这件事本身需要 16 行；剩下 14 条 K01 残留是纯 Java 簿记
（上表），要动它们得改非路由代码或做门禁规则校准，两者都不在本批授权内。

## 5. `cursor-driver` 角色

- 本批**新增 0 条标记**，`roleMarked 48 → 48`、`staleRoleMarkers 0 → 0`。
- 理由与逐条清单见 `role-markers.txt`：新增的 15 行都在"一次调用/状态→文案/Java 子块遍历"，
  没有一行是"驱动 native 游标或句柄的循环与绑定"，按 DA199 的窄定义不得标记。
- 被删除的 35 行里没有带标记的行，所以不存在"标记变 stale"。

## 6. Ratchet（基线未动）

```
RESULT RATCHET: new=9 grown=0 stale=13 unexempted=873 roleMarked=48 (baseline 560) scopeA=0
```

- `new=9`：本批新增行落在 ratchet 键上的 9 个（16 条命中按 `file:owner:rule` 聚合后的键数），逐条：

  ```
  [new] MemoryBlockDBBase.java|probeRoute|R1   x7
  [new] MemoryBlockDBBase.java|probeRoute|R3   x1
  [new] MemoryBlockDBBase.java|imageFailure|R1 x1
  [new] MemoryBlockDBBase.java|imageFailure|R3 x1
  [new] MemoryBlockDBBase.java|routeFailure|R3 x1
  [new] MemoryBlockDBBase.java|routeFailure|R7 x1
  [new] MemoryBlockDBBase.java|readFault|R1    x1
  [new] MemoryBlockDBBase.java|readFault|R3    x1
  [new] MemoryBlockDBBase.java|walkInto|R2     x1
  ```

- `stale=13`：基线里记录、本批已不存在的键（删掉的路由判定行），逐条：

  ```
  [stale] getByteBody|R1 baseline 2   [stale] getByteBody|R7 baseline 1
  [stale] getBytesBody|R2 baseline 1  [stale] getBytesBody|R7 baseline 1
  [stale] isNativeReadAvailable|R1 baseline 3   [stale] isNativeReadAvailable|R7 baseline 3
  [stale] canRouteToNative|R1 baseline 3        [stale] canRouteToNative|R2 baseline 1
  [stale] canRouteToNative|R7 baseline 3
  [stale] readNative|R3 baseline 4    [stale] readNative|R7 baseline 1
  [stale] pushNativeProjectionKeys|R1 baseline 1 [stale] pushNativeProjectionKeys|R2 baseline 1
  ```

- **基线文件未刷新**（按约定由 owner 在合并时批）。`ratchet-after.txt` 是原始输出。

## 7. 未验证与风险（如实）

1. **Java 未编译、未跑单测**：本沙箱无 JDK/Gradle。只做了隔离 `javac` 语法检查
   （307 条错误全是 `cannot find symbol` / `package ... does not exist`，0 条语法错误，
   `javac-syntax.txt`）。**这不代表没有类型错误**：无 classpath 时未解析类型会退化成错误类型，
   assignability 不会被判定 —— 本轮 CI 报的三处 `incompatible types` 就是这么漏掉的，
   类型正确性只以 CI 的 `:SoftwareModeling:compileJava` 为准（§10）。
2. **`.so` 未构建**：`cargo test` 走 `x86_64-unknown-linux-musl` + `rust-lld` 自包含链接，
   与发行 `.so` 的 glibc 链接不是同一条链。Java 侧 MethodHandle 描述符未做运行期校验
   （首个调用会以 `WrongMethodTypeException`/`UnsatisfiedLinkError` 立刻暴露）。
3. **CI 必看**：`MemoryBlockNativeDifferentialTest`（`expectedFileBytesHits == servedFileBytesHits`
   的对拍依赖"块首闸"语义）、`MemBlockDBTest#testInitializedBlockAcrossSubBlocks`（B1 红修）、
   `MappedBlockExplicitFailureTest` / `MemSliceOracle`（oracle 模式）、`AddressMapDBTest`（key 编码）、
   门禁 873 与 `header-exports` 317=317。
4. **行为边界**（DESIGN §7）：镜像 attach 时机提前（判定结果不变）；投影 `generation` 从两次 +1
   变一次 +1；`>8 GiB` 块跨 3 个以上 4 GiB key 窗口时投影整块跳过；基址创建从"逐 span 边界"
   变成"块首/块尾两点"（同一窗口内集合相同）。

## 8. 与 triage 建议的偏差（只这一处）

| 项 | triage | 本批 | 理由 |
|---|---|---|---|
| K05 入参 | `gn_mem_set_span_lengths(block_id, space, base, lengths[])` | `gn_mem_set_span_projection(block_id, space, base, read, write, execute, out)` | `lengths[]` 与镜像里 `sub_blocks()[i].byte_len` 是同一份数据（Java 就是用它构造 `lengths`），传进来只多一个 Java 数组构造循环（R2）。去掉后 Java 只剩一次调用；三个布尔替代 `perm`，把壳里那行三元也去掉。语义、顺序、原子性、best-effort 不变。 |
| K01 flags | 建议形状里无 flags | 最终无 flags | 中途试过用 flags bit0 承载测试树 mapped oracle，但那样"块首是 buffer、后面是 mapped"的块在 oracle 模式会由"内核服务"变成"抛 mapped 失败"，与旧行为不符；改为把两道块级闸原样留在壳里 short-circuit，ABI 因此更小。 |

## 9. 证据路径

`docs/programdb/evidence/rust-core/c2/C2-B2/`

| 文件 | 内容 |
|---|---|
| `DESIGN.md` | 设计冻结稿（含 DA123 反转边界、偏差理由、已知边界） |
| `CONTRACT.md` | ABI 契约（签名/状态/错误码/生命周期） |
| `EQUIVALENCE.md` | 两侧对拍口径与逐用例结果、Java 侧静态论证、CI 必看项 |
| `gate-delta.txt` | 门禁 SUMMARY / 逐 owner 增减 / 15 条新增命中逐行 |
| `role-markers.txt` | 本批 0 新增标记的理由与证据 |
| `cargo-test-baseline.txt` / `cargo-test-after.txt` | 979 → 1036 passed，0 failed |
| `ratchet-after.txt` | Ratchet 原始输出（基线未刷新） |
| `header-exports-baseline.txt` / `header-exports-after.txt` | 315=315 → 317=317 |
| `javac-syntax.txt` | 隔离语法检查（0 语法错误；**不代表无类型错误**，见下注） |
| `ci-fix.txt` | CI 首次红的修复记录（三处返回类型 + fmt），含口径更正 |
| `fmt-check.txt` | `cargo fmt --check` 退出码 0 |

## 10. CI 红修复（本轮补）

CI 在 `base-tests` / `mem-regression` 报了三处编译错误，另报 `cargo fmt --check` 7 处；两件都已修：

| 现象 | 根因 | 修法 |
|---|---|---|
| `MemoryBlockDBBase.java:818/:853/:930` `incompatible types: MemoryAccessException cannot be converted to RuntimeException` | `mappedFailure(...)` 返回 checked 的 `MemoryAccessException`（老路径就是 `throw mappedFailure(...)`，`:598` 同形），本批新增的 `imageFailure`/`routeFailure`/`readFault` 被我声明成 `RuntimeException` | 三个辅助方法返回类型改为 `MemoryAccessException`；其中"其余情况"分支由 `return new IllegalStateException(...)` 改为方法内 `throw`，**两个分支抛出的类型与老路径逐一相同**（mapped → checked，其余 → unchecked）；`probeRoute` 相应加 `throws MemoryAccessException`（两个调用方本来就声明了）。没有包装、没有改 `mappedFailure` 的既有契约 |
| `cargo fmt --check` 7 处（`ffi_mem.rs:6165,6185`；`tests/mem_route_projection_no_jvm.rs:32,184,298,323,350`） | 提交前没跑 fmt | `cargo fmt` 后 `cargo fmt --check` 退出码 0；语义零改动，`cargo test` 仍 36 suites / 1036 passed / 0 failed，门禁仍 873 |

**口径更正**：上一轮我把"`javac` 全部报 cannot find symbol"当成"没有类型错误"写进了证据。这是错的：
无 classpath 时未解析的类型会退化成错误类型，`incompatible types` 这类判定根本不会发生。
`javac-syntax.txt` 现在明确写着它只做语法/形状检查；类型正确性以 CI 的
`:SoftwareModeling:compileJava` 为唯一判据。

## 11. 复现命令

```bash
# 内核测试（沙箱内可跑：musl 自包含链接）
cd native/ghidra-native
RUSTFLAGS="-C linker=$(rustc --print sysroot)/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld -C link-self-contained=yes" \
  cargo test --target x86_64-unknown-linux-musl

# 门禁与头文件
pwsh -NoProfile -File docs/programdb/tools/check-thin-shell.ps1 -JsonOut gate.json
pwsh -NoProfile -File docs/programdb/tools/check-thin-shell.ps1 -Mode Ratchet
pwsh -NoProfile -File docs/programdb/tools/check-header-exports.ps1

# CI（本沙箱不具备）
gradle :Framework:SoftwareModeling:test --tests '*MemoryBlockNativeDifferentialTest*'
```
