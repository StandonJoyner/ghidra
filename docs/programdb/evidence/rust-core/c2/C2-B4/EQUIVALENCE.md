# C2 B4 等价性口径

本批只对比一个判定：**区间是否与已有块重叠**。两个 Java 原语是

- `MemoryMapDBBase.checkRange`：`allAddrSet.intersects(start, end)`（创建路径，5 个调用点）
- `MemoryMapDBBase.moveBlockBody`：`set.intersects(newStartAddr, newEndAddr)`，其中
  `set = new AddressSet(allAddrSet); set.delete(block.getStart(), block.getEnd())`

## 1. 真值表（逐格对拍，Rust 侧 `tests/mem_struct_fit_no_jvm.rs` 10 用例覆盖标 ★ 的格）

| # | 情形 | 旧 Java | 新内核 | 用例 |
|---:|---|---|---|---|
| 1 | 区间整体在第一块之前 | 不重叠 | `FIT_OK` | ★ `fit_allows_a_free_interval_and_both_sides` |
| 2 | 区间整体在最后一块之后 | 不重叠 | `FIT_OK` | ★ 同上 |
| 3 | 区间 == 整块 | 重叠 | `FIT_OVERLAP` | ★ `fit_reports_overlap_on_every_edge` |
| 4 | 区间 == 块首字节 / 块尾字节 / 块内一字节 | 重叠 | `FIT_OVERLAP` | ★ 同上 |
| 5 | 区间比块低一个字节 / 高一个字节 | 重叠 | `FIT_OVERLAP` | ★ 同上 |
| 6 | 区间跨两块接缝 | 重叠 | `FIT_OVERLAP` | ★ 同上 |
| 7 | 区间包住所有块 | 重叠 | `FIT_OVERLAP` | ★ 同上 |
| 8 | 区间与块首尾相接（`end+1 == base`） | 不重叠 | `FIT_OK` | ★ `fit_treats_touching_blocks_as_free` |
| 9 | 移动：目标 == 自身区间 | `set.delete` 后不重叠 | `FIT_OK`（排除自身） | ★ `fit_excludes_only_the_named_block` |
| 10 | 移动：目标压到邻居 | 重叠 | `FIT_OVERLAP` | ★ 同上 |
| 11 | 移动：排除邻居 id | 不重叠 | `FIT_OK` | ★ 同上 |
| 12 | 排除一个不存在的 id | 同未排除 | `FIT_OVERLAP` | ★ 同上 |
| 13 | 另一个空间同偏移 | 不重叠（AddressSet 按空间） | `FIT_OK` | ★ `fit_answers_per_space` |
| 14 | 空间内没有任何块 | 不重叠 | `FIT_OK` | ★ 同上 |
| 15 | 未推送索引 | 不适用（Java 有 allAddrSet） | `FIT_NO_INDEX` + 壳显式失败 | ★ `fit_does_not_exist_without_an_index` |
| 16 | 索引被整表替换 | 随 `allAddrSet` 重建 | 随索引 | ★ `fit_survives_a_replaced_index` |
| 17 | 无符号空间、块在 u64 顶端（`base=0xFFFF..FF`, len 1） | `AddressSet` 按空间序 | `FIT_OVERLAP`（`offset_cmp` 无符号） | ★ `fit_uses_the_space_ordering_of_the_pushed_blocks` |
| 18 | 有符号空间、块在 `-1` | 同上 | `FIT_OVERLAP` | ★ 同上 |
| 19 | `start > end` | Java 不可达（`addNoWrap` 先抛） | `-2`，不写状态 | ★ `fit_rejects_bad_arguments_before_answering` |
| 20 | 查询后索引代际/块内容 | — | 不变 | ★ `fit_is_read_only` |

## 2. 判定顺序的保持（重要）

`checkRange` 的抛出顺序**逐条未动**：空间是内存空间 → 空间身份 → `size == 0` → `addNoWrap`
（`AddressOverflowException`）→ image base 跨越 → 重叠（`MemoryConflictException`）。
新内核调用插在**最后一步**，所以"两个条件同时不满足时抛哪个异常"与旧实现一致。

`moveBlockBody` 同样：`checkBlock` → `program.checkExclusiveAccess()` → overlay OTHER 限制 →
`addNoWrap` → 重叠 → 行重写。

## 3. 文案

重叠的两个产品文案逐字保留：

- `"%s"` → `"Part of range (" + start + ", " + end + ") already exists in memory."`
- `"Block move conflicts with another existing memory block"`

`FIT_NO_INDEX` 是新分支（旧 Java 没有"没有索引"这一态），按 C7 抛
`IllegalStateException("T1: structure admission has no native address index (fit N)")`，
不制造一条静默回退。

## 4. 本批实测（原生侧）

```
cargo test --target x86_64-unknown-linux-musl（自包含链接）
  38 个测试目标 / 1060 用例 / 0 失败
  其中 tests/mem_struct_fit_no_jvm.rs：10 passed / 0 failed
```

## 5. 未验证（本沙箱无 JDK / 无 glibc 链接器，交 CI）

| 项 | 判据 |
|---|---|
| `checkRange` / `moveBlockBody` 的 Java 端到端（创建冲突、移动冲突） | `:SoftwareModeling:compileJava` + `MemBlockDBTest` / `MemoryManagerTest` |
| `invokeExact` 六参数与 C 原型一致（B2 曾在此出错） | `mem-regression`（`buildNatives` 后真 `.so`） |
| overlay 空间里创建块的准入（新空间无块 → OK） | `MemoryManagerTest#testCreateOverlayBlock` |
| 结构事件顺序未受影响 | `MemoryEventDispatchNativeTest` |

## 6. 残留风险（如实）

1. 索引必须是块表的同代镜像。壳在 `initializeBlocks()` 里整表重建，创建/删除/移动路径都成对调用；
   若有第三方路径改块表而不调 `initializeBlocks`，内核答案会滞后——这种路径今天不存在，
   但它是本设计的**唯一前提**，已写进 CONTRACT §5.5。
2. `NO_INDEX` 分支无法在本地端到端跑（构造期就要求运行时存在），只能靠 Rust 用例覆盖内核侧状态。
