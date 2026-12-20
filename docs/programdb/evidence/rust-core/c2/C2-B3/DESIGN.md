# C2-B3 设计（冻结点）

- 批次：C2 内核批 **B3**（写侧：K02 单块写、K03 跨块写、K07 遗留 3 条多字节写）
- 基线：`master e38b7799`（B2 合并提交），工作分支 `c2/b3`
- 范围裁定：`c2-232/REPORT.md` §4 的 B3 行 + `clusters/K02.tsv` / `K03.tsv` / `K04.tsv`；
  **B1 REPORT §7 的 `gn_mem_put_multibyte` 草案在本文件定稿**（形状有收窄，§5.1 说明理由）
- 硬约束：**append-only**；`GN_ABI_VERSION` 仍 `0x0001_0006`；不改既有结构布局/错误码/签名；
  不动开关默认；不碰 B4、K09–K12
- 头文件：`include/ghidra_native_db.h` 仅在末尾追加（追加前以本文件报告）

---

## 0. 停项：K04 FileBytes 影子（10 条）不进入本批

**结论：K04 的 `fileBytesModified`（2 条）+ `refreshFileBytesAfterNativeWrite`（8 条）
共 10 条整体停在原地，本批一行不改。**

理由（写侧特别条款的判据）：

1. 这两处**不是写路径的字节裁定**，而是内核写完之后、Java `FileBytes` 影子链的
   **重建与变更通知**。`refreshFileBytesAfterNativeWrite` 遍历 `fileBytesAdapter`
   的行、`FileBytes.refresh` 重建节点表；`fileBytesModified` 把用到该 FileBytes 的
   块标脏，让下一次原生读重新推镜像。两者都要求"内核里有 FileBytes 行/节点模型"，
   而内核今天没有：`FileBytes` 的链、层、节点分配全在 Java（U5 只把"层→原链/层链"
   的记录推下来，不推节点表）。
2. 下沉它们等于让内核接管 `FileBytes` 的**回滚/通知契约**（写失败时影子必须保持
   旧节点表，写成功时必须与内核实际落盘一致）。这属于扩语义，超出 B3。
3. triage §6 已把 FileBytes 生命周期判给 LS-2；`gn_mem_file_bytes_changed` 也减不了
   行——循环与 `if` 仍在壳里。

K04 余下 7 条同样不动：`checkFileBytesRange`（2）/`deleteFileBytes`（1）/`inUse`（2）/
`getLayeredFileBytes`（2）分别属 FileBytes 参数面、W3b 删除路径（未获 W3a 取证放行）
与 Java adapter 域。

**跨块写与本停项的关系（明确边界）**：本批改的是 `setBytesBody` 的**状态码文案来源**
与**元素写入口**，`setBytesBody:2429` 与 `storeSingleBlockNative:1011` 调
`refreshFileBytesAfterNativeWrite` 的时机、次数、参数**一字未动**。因此"内核写后
Java 影子重建"的契约保持原状，不存在自行扩语义。

---

## 1. 为什么要两个符号

### 1.1 K02/K03：写拒绝的文案选择留在壳里，靠 Java 权重算

`storeSingleBlockNative` 拿到 `-12` 之后要分三种产品文案：

```java
if (touchesUninitialized(offset, len)) throw ...("Attempted to write to an uninitialized block");
if (isMappedBody())                     throw mappedFailure("write", count);
throw ...("not served ...");
```

`touchesUninitialized` 是壳自己遍历 `subBlocks` 的第二次判定（`MemoryBlockDB.java`
的子块表），而内核在 `plan_write_prefix` 里**已经算过同一件事**（它要决定写到哪个
span 停）。另外三处 `NativeMemoryView.GN_MEM_*` 常量把壳焊在内核类型上（R3/R7）。

→ 新增 `gn_mem_write_probe`：让内核把"这一窗行为什么写不下去"按**既有优先级**
说清楚，壳只做状态→文案。

### 1.2 K03：跨块写的状态词表是内核类型名

`setBytesBody` 的 `switch` 四个 `case NativeMemoryView.GN_CROSS_WRITE_*` 直接引用
`db.NativeMemoryView` 常量（4 条 R3）。词表本来就是 wire contract（0/1/2/3/4），
壳应持有自己的副本，就像 B2 对 `GN_MEM_ROUTE_*` 做的那样（`ROUTE_*`）。

### 1.3 K07 遗留：`setShort/Int/Long(..., isBigEndian)` 的端序分支

三条 `if (isBigEndian)` 只为选 `BIG_ENDIAN`/`LITTLE_ENDIAN` 转换器，然后立刻把那
两个字节交给跨块写。端序装配属于内核（读侧 `gn_mem_get_multibyte` 已经在核内做
同方向的换算），写侧补上即可让这三条分支消失。

---

## 2. `gn_mem_put_multibyte`（K07 遗留 3 条）

### 2.1 ABI 面（头文件末尾追加）

```c
GN_API int32_t gn_mem_put_multibyte(gn_handle bm, uint32_t space_id, int64_t start_offset,
                                    uint32_t width, uint32_t big_endian, uint64_t value,
                                    GnCrossReadResult *result);
```

- `width` ∈ {2,4,8}；`big_endian` ∈ {0,1}；`value` 是**元素值**（JVM 侧按
  `short`/`int`/`long` 符号扩展到 `int64` 再按位当作 `uint64`）。
- 复用 `GnCrossReadResult`：`count` = 实际写入字节数（0..width），`status` =
  `GN_CROSS_WRITE_*`，`end_addr` = 循环停下的地址。
- 返回码与 `gn_mem_put_bytes_at` 完全一致：`0` 循环跑过（读 `result`）、`-1` 坏句柄、
  `-2` 参数非法、`-101` panic。

### 2.2 语义

内核把 `value` 按 `width` 截出元素（`value.to_le_bytes()[..width]` 是最低有效字节，
与主机端序无关），按 `big_endian` 反转得到目标端序的 `width` 字节，然后**走
`cross_write_checked` 的同一条循环**（`ffi_mem.rs:3011`）：地址索引→块→下一地址，
跨块、贴洞、未初始化 span、mapped 未注册、FileBytes 无记录、部分写前缀、每块
`GN_EV_MEM_BYTES_CHANGED` 事件，全部由同一份代码决定。

即：`setShort/Int/Long(addr, v, isBigEndian)` 的字节结果与
`setBytes(addr, bytes(v, endianness))` **逐字节相同**，只是装配搬进内核。

### 2.3 为什么比 B1 §7 草案小（§5.1）

草案是 `(…, width, big_endian, count, in, in_len, result)` 的**数组**形状。核对
Java 侧后确认：`MemoryMapDBBase` 只有 `setShort/Int/Long` 三个元素写入口（无
`setShorts/setInts/setLongs`，全仓库 grep 为空），读侧的 `getShorts/getInts/getLongs`
数组形态在写侧没有对应物。保留 `count/in/in_len` 只会带来一个恒为 1 的 `count`、
一个恒为 `width` 的 `in_len` 和一个壳侧 8 字节临时数组。

故定稿为单元素 + `value`：覆盖全部 3 个调用点，参数从 9 个降到 7 个，且**不需要**
Java 侧先构造字节数组。

---

## 3. `gn_mem_write_probe`（K02 写拒绝文案）

### 3.1 ABI 面（头文件末尾追加）

```c
#define GN_MEM_WRITE_PROBE_OK            0u  /* 这一窗行内核写得下去 */
#define GN_MEM_WRITE_PROBE_UNINITIALIZED 1u  /* 窗内含 Uninitialized span */
#define GN_MEM_WRITE_PROBE_MAPPED        2u  /* 块首 span 是 mapped 种类 */
#define GN_MEM_WRITE_PROBE_NOT_SERVED    3u  /* 其余确定拒绝 */

GN_API int32_t gn_mem_write_probe(gn_handle bm, int32_t block_id, int64_t offset,
                                  int64_t len, uint32_t *out_status);
```

判据顺序（与 `storeSingleBlockNative` 现有三分文案的**优先级**一致）：

1. `UNINITIALIZED`：`image.resolve(offset, len)` 的 span 集里存在 `Uninitialized`
   （= 旧壳 `touchesUninitialized` 的判据，`MemoryBlockDBBase.java:1046-1058`）。
2. `MAPPED`：块 image 的**首个** sub-block 是 `BitMapped`/`ByteMapped`
   （= 旧壳 `isMappedBody()` 的判据，`MemoryBlockDB.java:857` 一带）。
3. `NOT_SERVED`：其余确定拒绝。用 `plan_write_prefix` 复判：返回 `Err`，或返回的
   可写前缀短于解析出的 span 总长（`Unrouted`/未注册 mapped/无层链记录/链不可达）。
4. `OK`：`plan_write_prefix` 覆盖了整个解析窗口。

这是**只读**探测：不写字节、不动计数器、不动 generation；`plan_write_prefix`
只解析 span 与记录，不打开链。

### 3.2 调用点

只在 `storeSingleBlockNative` 拿到 `-12` 之后调用一次，替换
`touchesUninitialized` + `isMappedBody()`（`MemoryBlockDBBase.java:1014-1029`）：

```java
int verdict = view.writeProbe(mgr, blockId, offset, len);
if (verdict == WRITE_UNINITIALIZED) { ... 原未初始化文案 ... }
if (verdict == WRITE_MAPPED)        { throw mappedFailure("write", WRITE_NOT_IN_BLOCK); }
throw new MemoryAccessException("... not served ...");
```

`WRITE_NOT_IN_BLOCK`（-12）作为 `mappedFailure` 的 code 参数传入，**保持异常文案
逐字不变**（旧代码传的是 `count`，值就是 -12）。

---

## 4. Java 落地（壳侧只做状态→产品文案）

| 文件 | 角色 | 改动 |
|---|---|---|
| `db/NativeMemoryView.java` | `marshalling` | 2 个 `MethodHandle` + `Bind`；`putMultibyte(manager, spaceId, startOffset, width, bigEndian, value)`、`writeProbe(manager, blockId, offset, len)` |
| `mem/MemoryMapDBBase.java` | `l0-guard` | 壳常量 `WRITE_OK/WRITE_NO_BYTES/WRITE_NOT_SERVED/WRITE_INTERNAL/WRITE_UNINITIALIZED` + `WRITE_NOT_IN_BLOCK`/`WRITE_MAPPED_UNSUPPORTED`；`switch`→`if` 链（`verdict` 先入局部变量）；`setBytesBody` 尾部分发抽 `handleWriteResult`；`setShort/Int/Long` 三个带端序变体改走 `setElementBody` |
| `mem/MemoryBlockDBBase.java` | `l0-guard` | 壳常量同上（`WRITE_MAPPED_UNSUPPORTED`/`WRITE_NOT_IN_BLOCK`）；`-12` 分支改 `view.writeProbe(...)`；删 `touchesUninitialized` |

**参数个数一致性**（B2 的教训）：`FunctionDescriptor`、C 原型、Rust 导出、
`invokeExact` 四处必须同个数：

| 符号 | 参数个数 | 形状 |
|---|---|---|
| `gn_mem_put_multibyte` | 7 | `LONG, INT, LONG, INT, INT, LONG, ADDRESS` |
| `gn_mem_write_probe` | 5 | `LONG, INT, LONG, LONG, ADDRESS` |

### 4.1 壳常量取值（wire contract，非策略）

```java
WRITE_OK = 0; WRITE_NO_BYTES = 1; WRITE_NOT_SERVED = 2; WRITE_INTERNAL = 3; WRITE_UNINITIALIZED = 4;
WRITE_NOT_IN_BLOCK = -12; WRITE_MAPPED_UNSUPPORTED = -20;
```

### 4.2 `setElementBody` 的形状

```java
private void setElementBody(Address addr, long value, int width, boolean bigEndian)
        throws MemoryAccessException
```

不再有 `if (isBigEndian)`：两个变体（默认端序 / 显式端序）都委托到这里，
`isBigEndian` 作为参数直传内核。`BIG_ENDIAN`/`LITTLE_ENDIAN`/`defaultEndian` 三个
`DataConverter` 若因此无引用则一并删除（本批会核对引用）。

---

## 5. 决策登记

### 5.1 定稿形状小于 B1 §7 草案

见 §2.3。理由：写侧无数组入口；草案的 `count/in/in_len` 在本批 3 个调用点恒为
`1/width/width`。B2 对 `gn_mem_set_span_lengths` → `gn_mem_set_span_projection`
做过同类收窄并登记，本批沿用该处置。

### 5.2 不动 `-12` / `GN_CROSS_WRITE_*` 的既有语义

`gn_mem_put_into`、`gn_mem_put_bytes_at` 的错误码、部分写窗口、事件时机全部原样。
新增的 `gn_mem_put_multibyte` 只是**调用**同一条循环，不复制一份。

### 5.3 `write_probe` 的 `MAPPED` 判据是"块首 span"而非"窗口内 span"

因为旧壳 `isMappedBody()` 看的就是 `subBlocks.get(0)`，换判据会改变产品文案选择
（`mappedFailure` 的文案 vs "not served"）。`route_probe` 的 `MAPPED_UNSUPPORTED`
才按窗口内 span 判——两者服务于不同的旧代码，不能统一。

### 5.4 不碰

B4、K09–K12、W3b（`deleteFileBytes`）、`FileBytes` 节点表/影子链
（`refreshFileBytesAfterNativeWrite`、`fileBytesModified`）。

---

## 6. 对拍口径（§EQUIVALENCE）

| 项 | 原生侧（Rust 用例） | Java 侧（转写 oracle） |
|---|---|---|
| 单元素写字节 | `gn_mem_put_multibyte` 写后 `gn_mem_get_into` 读回 | `bytes(value, width, endian)` 转写 |
| width=1 等价 | 不存在（width ∈ {2,4,8}） | `setBytes` 原路径 |
| `big_endian` 互换 | 同一 value 两种端序读回互为反转 | 同上 |
| 跨块 | 两块相邻 + 窗口跨缝，逐块读回 | 逐块 `putBytes` |
| 贴洞/越界 | `WRITE_NO_BYTES` / 短写 `count` | 原 `setBytes` 语义 |
| 未初始化 | `WRITE_UNINITIALIZED` + 前缀 | 原未初始化文案 |
| mapped 未注册 | `WRITE_NOT_SERVED` | `mappedFailure` |
| `in_len` 不符 | — | —（§2.3 已删该参数） |
| 探针四状态 | `OK/UNINITIALIZED/MAPPED/NOT_SERVED` | 旧 `touchesUninitialized` + `isMappedBody()` 真值表 |

---

## 7. 未验证项（交 CI）

- Java 编译（`:SoftwareModeling:compileJava`）与 Java 单测
- `.so` 构建（本沙箱无 bison/flex/glibc 链接器；`cargo test` 走 musl 自包含链接）
- 门禁 `-Mode Full` 与 `check-header-exports` 在 CI 环境的重跑
