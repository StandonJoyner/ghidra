# C2 内核批 B3 报告（写侧：K02 单块写 + K03 跨块写 + K07 遗留 3 条）

- 基线：`master e38b7799`（B2 合并提交）
- 交付分支：`c2/b3`
- 范围：`c2-232/clusters/K02.tsv`（14）+ `K03.tsv`（11）+ `K04.tsv` 的 10 条 + B1 §7 遗留
  3 条（`setShort/setInt/setLong`，`gn_mem_put_multibyte`）
- 落地形状：`gn_mem_put_multibyte`（K07，B1 §7 草案**定稿并收窄**，DESIGN §2.3）
  + `gn_mem_write_probe`（K02，写拒绝四状态）
- 硬约束：append-only；`GN_ABI_VERSION` 仍 `0x0001_0006`；不动开关默认；不碰 B4 与
  K09–K12；不改既有结构布局/错误码/签名；`cursor-driver` 角色标记 **0 条新增**

## 0. 先说停项：K04 FileBytes 影子 10 条未做（按写侧特别条款停）

`c2-232/clusters/K04.tsv` 的 10 条 `fileBytesModified`(2) + `refreshFileBytesAfterNativeWrite`(8)
**整体停在原地**。判据是用户给的写侧条款（"FileBytes 影子和跨块写如果牵动 Java 侧的
变更通知/回滚，先停下说明"）：

1. 这两处不是"字节裁定"，而是内核写完之后 Java `FileBytes` 影子链的**重建与变更通知**
   （`FileBytesAdapterV0:155` 读行 → `FileBytes.refresh` 重建节点表；`fileBytesModified`
   把用到该 FileBytes 的块标脏）。下沉要求内核持有 FileBytes 的行/节点模型——内核今天
   没有（U5 只推"层→原链/层链"记录，不推节点表）。
2. 下沉等于让内核接管影子链的**回滚/通知契约**（写失败时影子必须停在旧节点表，写成功
   时必须与内核落盘一致），属扩语义，超出 B3。
3. triage §6 已把 FileBytes 生命周期判归 LS-2；`gn_mem_file_bytes_changed` 也减不了行
   （循环 + `if` 仍在壳里）。K04 余下 7 条（`checkFileBytesRange` 2、`deleteFileBytes` 1、
   `inUse` 2、`getLayeredFileBytes` 2）分别属 FileBytes 参数面、W3b（未获 W3a 取证放行）
   与 Java adapter 域，同样不动。

**边界说明**：本批改的是写入口与状态文案来源，`setBytesBody` 与
`storeSingleBlockNative` 里调用 `refreshFileBytesAfterNativeWrite` 的时机、次数、参数
**一字未动**（`MemoryMapDBBase:2473`、`MemoryBlockDBBase:1021`）。因此写后影子重建契约
保持原状，不存在自行扩语义。

## 1. 结果一览

| 项 | 基线 | 本批 | 判定 |
|---|---|---|---|
| 门禁 `unexempted`（Full） | 873 | **859** | ≤ 873 ✅（−14） |
| 门禁 `roleMarked` / `staleRoleMarkers` | 48 / 0 | **48 / 0** | 本批新增标记 0 条 ✅ |
| `check-header-exports` | 317=317 | **319=319** | PASS |
| `cargo test`（musl 自包含链接） | 36 目标 / 1036 用例 | **37 目标 / 1050 用例 / 0 失败** | 全绿 ✅（+14 用例） |
| `cargo fmt --all -- --check` | — | 退出码 0 | ✅ |
| Ratchet（基线未刷新） | — | `new=5 grown=0 stale=6`（baseline 556） | 见 §5 |
| Java 编译 / Java 单测 / `.so` | — | **未执行**（本沙箱无 JDK、无 glibc 链接器） | 交 CI，见 §7 |

## 2. ABI 面

新增 2 个导出、0 个结构体，追加在 `include/ghidra_native_db.h` 的 B2 段之后：

```c
int32_t gn_mem_put_multibyte(gn_handle bm, uint32_t space_id, int64_t start_offset,
                             uint32_t width, uint32_t big_endian, uint64_t value,
                             GnCrossReadResult *result);

#define GN_MEM_WRITE_PROBE_OK            0u
#define GN_MEM_WRITE_PROBE_UNINITIALIZED 1u
#define GN_MEM_WRITE_PROBE_MAPPED        2u
#define GN_MEM_WRITE_PROBE_NOT_SERVED    3u
int32_t gn_mem_write_probe(gn_handle bm, int32_t block_id, int64_t offset, int64_t len,
                           uint32_t *out_status);
```

- 写侧结果复用既有 `GnCrossReadResult`（32B/8），探针用 `uint32_t*`；无新结构，故无新
  `_Static_assert`。
- 既有 `gn_mem_put_into` / `gn_mem_put_bytes_at` / `gn_mem_route_probe` /
  `gn_mem_set_span_projection` 原样保留。
- 完整契约见 `CONTRACT.md`。

## 3. 改动统计

| 文件 | +/- | 内容 |
|---|---|---|
| `native/ghidra-native/src/db/ffi_mem.rs` | +232 / −0 | `put_multibyte_checked`（`element_bytes` 装配 + 复用 `cross_write_checked`）、`write_probe_checked`（四分法，锁释放后再复判）、两个导出与常量 |
| `native/ghidra-native/include/ghidra_native_db.h` | +45 / −0 | 上面 2 个导出 + 4 个探针常量 + 契约注释 |
| `native/ghidra-native/tests/mem_write_probe_multibyte_no_jvm.rs` | +544（新文件） | 14 个用例：6 组 width×端序对拍、接缝、贴洞、未初始化、参数闸、探针四状态、只读性 |
| `Ghidra/Framework/DB/src/main/java/db/NativeMemoryView.java` | +101 / −0 | `memPutMultibyte`/`memWriteProbe` 两个 `MethodHandle` + `Bind` + `putMultibyte`/`writeProbe` |
| `Ghidra/Framework/SoftwareModeling/.../MemoryMapDBBase.java` | +140 / −99 | 壳常量 `WRITE_OK/NO_BYTES/NOT_SERVED/UNINITIALIZED`；`switch`→`verdict` 的 `if` 链；抽 `beginNativeWrite`/`finishWrite`/`setElementBody`；三个 `set*Body` 端序分支删除 |
| `Ghidra/Framework/SoftwareModeling/.../MemoryBlockDBBase.java` | +22 / −30 | 壳常量 `WRITE_PROBE_*`/`WRITE_NOT_IN_BLOCK`/`WRITE_MAPPED_UNSUPPORTED`；`-12` 分支改用 `view.writeProbe`；删 `touchesUninitialized` |

## 4. 逐簇减少条数（净 −14）

| 簇 | 内容 | 净减 | 去向 |
|---|---|---|---|
| **K02** | `storeSingleBlockNative` 8 + `touchesUninitialized` 2 | **−10** | 三处 `NativeMemoryView.GN_MEM_*`（R3+R7）改壳常量 = −6；`-12` 分支的 `touchesUninitialized` 判定（R1）= −1；子块遍历（R1+R2）= −2；`isMappedBody()` 在 `-12` 分支的重复判定（R1）= −1 |
| **K03** | `setBytesBody` 8，抽出的 helper 新增 6 | **−3** | 4 个 `case NativeMemoryView.GN_CROSS_WRITE_*`（R3）消失 = −4；`setBytesBody` 其余 −4（`view` 局部量、`switch` 相关）；helper 带来的 +6 是同一批行的重新归属（`beginNativeWrite` R1×3 + R3×1、`finishWrite` R3×1、`setElementBody` R3×1） |
| **K07** | `setShortBody`/`setIntBody`/`setLongBody` 的 `if (isBigEndian)` | **−3** | 端序装配搬进内核（`gn_mem_put_multibyte`） |
| 绑定 | `NativeMemoryView.putMultibyte` 的 bind 符号名 | **+2** | append-only 导出的固有命中（R7 匹配 `"gn_mem_put_multibyte"`） |

逐条 owner 增量与 `new=5` 清单见 `gate-delta.txt`。

## 5. Ratchet（基线未刷新，按约定交审批人）

```
RATCHET new=5 grown=0 stale=6 unexempted=859 baseline=556
  [new] MemoryMapDBBase.java|beginNativeWrite|R1 x3   （原 setBytesBody 的三条前置闸搬家）
  [new] MemoryMapDBBase.java|beginNativeWrite|R3 x1   （dbHandle 搬家）
  [new] MemoryMapDBBase.java|setElementBody|R3 x1     （新入口的返回类型）
  [new] MemoryMapDBBase.java|finishWrite|R3 x1        （新 helper 的形参类型）
  [new] NativeMemoryView.java|putMultibyte|R7 x2      （bind 符号名，固有）
  [stale] MemoryBlockDBBase.java|touchesUninitialized|R1 / R2   （方法已删）
  [stale] MemoryBlockDBBase.java|storeSingleBlockNative|R7 x3   （改壳常量）
  [stale] MemoryMapDBBase.java|setShortBody|R1、setIntBody|R1、setLongBody|R1
```

`new` 的 5 条**没有一条是本批新增的判定逻辑**：4 条是搬家/新 helper 的类型与闸，
1 条是绑定符号名。基线文件未改。

## 6. 验证口径（原生侧实测）

`cargo test --target x86_64-unknown-linux-musl`（自包含链接）：

```
37 个测试目标、1050 用例、0 失败
其中 tests/mem_write_probe_multibyte_no_jvm.rs：14 passed / 0 failed
```

对拍口径（详见 `EQUIVALENCE.md`）：

- 元素字节：`width∈{2,4,8} × big_endian∈{0,1} × 正负值`，写后经 `gn_mem_get_into` 读回，
  与 Java `DataConverter` 的转写逐字节比对；
- 跨块：4 字节元素写在块接缝，两侧各落 2 字节，`count=4`、`status=OK`；
- 拒绝码：贴洞 `NO_BYTES`、未初始化 `UNINITIALIZED`（含 `count=2` 的部分写前缀）、
  参数闸全 `-2`、坏句柄 `-1`；
- 探针：`OK`/`UNINITIALIZED`/`MAPPED`/`NOT_SERVED` 四状态 + 与旧壳两问的真值表 +
  "探针只读"（扫一遍判定后所有块字节不变）。

## 7. 未验证项（交 CI）

| 项 | 原因 | CI 判据 |
|---|---|---|
| Java 编译 | 本沙箱无 JDK（`java: command not found`） | `:SoftwareModeling:compileJava`（B2 的教训：`javac` 冒烟抓不到类型错，必须以 Gradle 编译为准） |
| Java 单测 / slice oracle | 同上 | `base-tests`、`mem-regression` |
| `.so` 构建与 JVM 内 `invokeExact` | 无 glibc 链接器（仅 musl 自包含） | `buildNatives` + `mem-regression` |
| 端到端 `setShort/Int/Long` 字节回读 | 需 JVM + 原生库 | `mem-regression` 的写侧用例 |

## 8. 本批明确没做的事

- K04 全部 10 条（§0）；K04 余下 7 条同样未动；
- W3b `deleteFileBytes`（未获 W3a 取证放行）；
- B4、K09–K12；
- 不刷新 Ratchet 基线、不动开关默认、不 bump `GN_ABI_VERSION`、不改既有导出语义；
- 未新增任何 exemption register 行。
