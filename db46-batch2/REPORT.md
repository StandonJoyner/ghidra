# DB46 批次 2 交付报告（RC-2：原生主键流折返/起点语义）

- 基线：master `f66379a6feb957ebd9651e06aeb605802bb43592`（批次 1 已合并 PR #14）
- 分支：`db46/batch2`（基于基线新建，非 detached HEAD），tip `7c52e5ef1d43bed547030af330019f359386324b`
- 未 push、未合 master、未改全局 git 配置
- 依据：`/trae/shared/agv2_71d9804228987618ad97e6bef34805d1fdb15ef9/db46-triage/REPORT.md` §3 步骤 3（RC-2）；
  旧 46 条原文 `/trae/shared/agv2_b1c825bb5f69603613df9ac18fdb9add0043814d/db46/`（failures.tsv / clusters.md）

---

## 0. 摘要（先看这里）

1. **RC-2 本体已修**：`NativePrimaryKeyIterator` 折返（next→previous、previous→next）现在**重复当前行**，
   与 Java `FieldIndexTable.PrimaryKeyIterator` 的 `hasNext`/`hasPrev` 位逐位对齐；起点
   （`indexIteratorBefore/After(col,value[,pk])`）仍然**停在行上**，经模型对拍确认本来就正确，本批未改边界构造。
2. **`FieldIndexTable` 与内核 `field_iter.rs` 未改**：缺陷全在折返这一步的 Java 状态机里。内核只提供
   "上下界 + 方向"的游标，重复当前行不需要内核参与（§2.3）。因此**无 `.so` 重建、无 ABI 变更**。
3. **批次 1 的 `0x35/0x7x` 键序门控原样保留**；`GN_ABI_VERSION` 未动；没有做 RC-3 的 delete 回落。
4. **当前 30 条的拆分**（按任务要求 1 先报，§1 有逐条推导）：

   | 类别 | 条数 | 本批 |
   |---|---|---|
   | RC-2 折返（`:687` 一带的多方向块） | **14**（两表各 7 个 iterate 方法） | **修** |
   | RC-1 残留 `0x37`（`IndexField(FixedField10, Long)` 未映射键序） | **13**（`:165`×6、`:350/:359`×6、`:891`×1） | **不修，报拆分** |
   | RC-3 原生索引行只读（`:972`、`:980`） | 2 | 不修（任务要求 3 明确不做） |
   | RC-4 `isConsistent`（`:1230`） | 1 | 不修 |

   合计 14+13+2+1 = 30 ✔
5. 预期：**DB 30 → 16**（`DBFixedKeyIndexedTableTest` 8→1，`DBIndexedTableTest` 22→15），`new=0`，SM 不变。
   要把 16 再压下去，需要追加"批次 3：`0x37` 门控"（§6，一行改动，我没有自行落在本批）。
6. **取数限制（不谎报）**：run 50513595924 的 XML 本沙箱取不到（未认证 + 配额 403，UI 端点 404，见 §1.1），
   下面的逐条归组是**基于旧 46 条原文 + 批次 1 代码 + 测试结构的推断**，并给出可证伪点（§6 末）。

---

## 1. 当前 30 条的取数与归组

### 1.1 取数情况

| 路径 | 结果 |
|---|---|
| `curl https://api.github.com/repos/StandonJoyner/ghidra/actions/runs/50513595924/artifacts` | `403 API rate limit exceeded for 45.78.224.19`（未认证 60/h；等到 reset 后配额又被同 IP 其它客户端吃满，二次 reset 到 `02:26:46`） |
| `curl -L https://github.com/StandonJoyner/ghidra/actions/runs/50513595924/artifacts/17321021384` | `404`（重定向到 `/suites/136506150232/artifacts/…`，需登录） |
| `curl -L https://api.github.com/repos/StandonJoyner/ghidra/actions/artifacts/17321021384/zip` | `403`（配额；而且 GitHub 的 artifact 下载端点本身要求 token，即便有配额，未认证也拿不到） |

能拿到的公开元数据：job 名 `db46-batch1-native2`，artifact 1 个 —— id `17321021384`，
name `db46-batch1-native2`，digest `sha256:bf5847abc3aa17d99da77ae014120c790248d0a832d2afa62791c1f95908891d`，
run 时长 17m46s。**XML 内容拿不到。**

> 要补齐这一步，请在推送会话里 `gh run download 50513595924 -n db46-batch1-native2`（有 token），
> 或把 zip 放到共享盘；我这边拿到就能把 §1.2 的"推断"改成"逐条实测"。

因此归组依据是三条可核对的事实：

- 你给的当前计数：DB `635/30/0/30`，`DBFixedKeyIndexedTableTest` 8 + `DBIndexedTableTest` 22；
- 旧 46 条原文（failures.tsv）行号在 master 上无漂移（triage §0 已逐行核对）→ "哪个方法失败"是确定的；
- 批次 1 只把 `0x35`/`0x7x` 两个形状收去 Java，哪些断言会因此不再触发是可静态判定的。

**行号会漂移**：每个方法只报第一处失败。批次 1 之前，FixedKey 的 iterate 方法在 `:464`（after-末值）就红；
门控之后这些点转 Java 不再红，它们会**继续往下跑**，首个失败点后移到多方向折返块（`:680`/`:687`）。
所以当前 30 条的"行号"必须来自新 XML，本报告只能给到"断言位置"级别的定位。

### 1.2 30 条的逐条对照

**A. `DBFixedKeyIndexedTableTest`：22 → 8**（FixedField10 主键，索引键 `0x71–0x77`）

| 旧失败点 | 方法（各 1 条） | 断言内容 | 现状 |
|---|---|---|---|
| `:464` ×5、`:469` ×2 | testRandom/Forward/Backward/StoredRandom/StoredForward/StoredBackwardRecordIterator、testRandomRecordIteratorUndoRedo（共 7 个 iterate 方法） | 先 `:464` 的 after-末值 `!hasNext()`，再 `:469` 的首值 `!hasPrevious()`，最后 673-730 的多方向块 | **RC-2**：`0x7x` 门控让 `:464/:469` 转 Java 后，这 7 个方法改在多方向块失败（`:687` 一带），本批修 |
| `:972` ×1 | testIndexFieldIteratorDelete | `indexFieldIterator().delete()` | **RC-3 只读**，本批按规格不做 |
| `:321` ×4、`:319` ×2 | 6 个 update 方法 | 更新后 `indexIteratorBefore(col, v[,pk])` 正向/反向遍历 | RC-1 `0x7x`，门控后转 Java → **已修** |
| `:165` ×6 | 6 个 findRecords 方法 | `findRecords` 主键集合不等 | RC-1 `0x7x`，门控后转 Java → **已修** |
| `:913`、`:1154` | testRecordIteratorDelete、testRecordIteratorExtents | 反向区间整段为空（0 条 / 30 条一条不出） | RC-1 `0x7x`（`Short.MAX` 在 unsigned 序里的位置）→ **已修** |

8 = 7（RC-2）+ 1（RC-3）✔ 与"22→8"吻合。

**B. `DBIndexedTableTest`：22 → 22（一条没变）**

| 旧失败点 | 条数 | 断言内容 | 归因 |
|---|---|---|---|
| `:687` ×7 | 7 | 多方向折返块 `assertEquals(recs[recIx--], previous())` | **RC-2**：多个方法（Int/Short/Long/…）在**第一列**就撞上多方向块，根本走不到后面那一列；本批修 |
| `:165` ×6 | 6 | `findRecords` 主键集合不等 | **RC-1 残留 `0x37`**（§1.3）：`0x35` 门控与它无关，所以一条没变 |
| `:350` ×2、`:359` ×4 | 6 | update 后 `indexIteratorBefore/After(col,v)` 起点遍历 | **RC-1 残留 `0x37`**：update helper 没有折返块，它的首个失败点在逐列的起点遍历上，正是 `0x37` 列 |
| `:891` ×1 | 1 | delete-all 的正向遍历（`indexIterator(col)` 走**纯 Java**） | 未归因（0.4 疑 `0x37` 连带；该路径无原生迭代器） |
| `:980` ×1 | 1 | `indexFieldIterator().delete()` | RC-3，不做 |
| `:1230` ×1 | 1 | `dbh.isConsistent()` false | RC-4，不做 |

7 + 6 + 6 + 1 + 1 + 1 = 22 ✔

**为什么 B 的 update/find 不属于 RC-2**：两者都是**单向**扫描（`indexIteratorBefore(col,v)` 后只用 `next()`；
`findRecords` 走 `findPrimaryKeysNative` 点查），既没有折返，也没有 `indexIteratorBefore/After` 的重复语义参与。
它们失败的唯一公共形状是"某一列的键序/边界与 Java 不一致"，而那正好是 `0x37`。

### 1.3 `DBIndexedTableTest` 的 `0x37` 取证（RC-1 的第三种形状）

`DBTestUtils.ALL_TYPES` 的索引列是 `{2,3,4,5,6,7}` = Int / Short / Long / String / Binary / **FixedField10**。
Long 主键（`0x03`）下最后一列的索引键类型是 `(0x03 << 4) | 0x07 = 0x37`
（`Field.FIXED_10_TYPE = 7`，`IndexField.getIndexFieldType`）。

1. **`0x37` 不在批次 1 的门控里**：`isRoutableKeyType(0x37)` → `type < 0x70` → `true`，四个原生入口照旧服务它。
2. **内核没有 `0x37` 的键序**：`table.rs: KeyOrder::for_key_type` 只映射 `0x00/0x03/0x30–0x36/0x34/0x80–0x84`，
   `0x37` 落到 `_ => Self::unsigned()` —— 尾部 8 字节主键按**无符号**比。
3. **Java 按有符号比**：`IndexField.compareTo(DataBuffer,…)` → `LongField.compareTo(buffer,offset)` 用
   `value < otherValue`（Java long，有符号）。`FixedField10.compareTo` 才用 `Long.compareUnsigned`
   —— 这一段内核碰巧一致，所以 `0x77` 一直没问题。

后果不止"同值组内错序"，而是**上下界反了**：`NativeIndexFieldIterator.bounds` 用
`primaryKey.getMinValue()/getMaxValue()`；`LongField.MIN_VALUE` 编码 `80 00 … 00`、`MAX_VALUE` 编码 `7f ff …`，
在 unsigned 序里 `0x80…` **大于** `0x7f…`，于是 `[value+minPk, value+maxPk]` 成了"下界高于上界"，
只有**负数主键**落在里面 —— 正主键的行被点查/区间扫描整片漏掉。`DBIndexedTableTest` 的主键是随机 long，
正负都有（失败原文里出现过 `0xfffffffffffffcf3`），所以 `:165` 的集合比较必然不等、update 的起点遍历也会偏。

对照 `0x77`（FixedField10 列 + FixedField10 主键）：两侧都无符号，`MIN=全 0`、`MAX=全 ff`，方向一致 ——
这正是 `DBFixedKeyIndexedTableTest` 能干净地只剩"折返 + 只读"两类的原因。

按任务要求 1，我**停在这里报拆分**，没有把 `0x37` 塞进本批。

---

## 2. RC-2 改动

### 2.1 文件清单

| 文件 | 状态 | 说明 |
|---|---|---|
| `Ghidra/Framework/DB/src/main/java/db/NativePrimaryKeyIterator.java` | M (+45/-9) | 折返重复当前行；删掉死字段 `startApplied`；类注释重写 |
| `Ghidra/Framework/DB/src/main/java/db/NativeFallbackFieldIterator.java` | M (+8/-5) | **仅注释**：主键流折返已与 Java 同源，索引值流仍是邻居语义 |
| `Ghidra/Framework/DB/src/test/java/db/NativeIndexRowStreamTest.java` | M (+95) | 新增 2 条差分用例（脚本化折返，内核 vs Java oracle） |

`git diff --stat f66379a6 db46/batch2`：3 files changed, 148 insertions(+), 14 deletions(-)

### 2.2 语义对照

Java `PrimaryKeyIterator`（`FieldIndexTable.java:922-1089`）+ `Table.LongDurationFieldKeyIterator`
（`Table.java:4411-4760`）是一台 2 位状态机：

| 操作 | Java 底层 | 结果 |
|---|---|---|
| `next()` | `hasNext=F, hasPrev=T` | 交出当前行 |
| `previous()`（紧接 `next()`） | `hasPrev` 位为真 → 原样返回 | **重复当前行** |
| `previous()`（再来一次） | 真下移 | 邻居行 |
| `hasNext()`（只探不取） | 会预取并置位 | 预取行本身也能被 `previous()` 重复 |

原生侧按同一台机器改：`advance(ascending)` 先判断"要的方向 ≠ 当前行产生的方向"，就把当前行
（有 `pending` 用 `pending`，否则用 `lastBytes`）当作 pending 返回，**不开游标、不动内核状态**；
再下一步同方向才走 `position()`，用 `BOUND_EXCLUSIVE` 从该行旁边重开 —— 即原来的邻居逻辑，只是推迟一步。
`primed` 例外保留：DA150 的 prime 探针行不是"已交出"的行（Java 等价状态是"构造后站在 start 行、hasPrev=F"），
所以它不参与折返重复。

### 2.3 为什么不动 `FieldIndexTable` / `field_iter.rs`

- 起点定位本来是对的：`nativeSingleValueKeyIterator` 把 `(value, minPk|maxPk|pk)` 作为 `start`，
  `position()` 按 `before` 给 `INCLUSIVE`/`EXCLUSIVE`，与 Java 构造函数
  "`fieldKeyIterator(min,max,start)` → `next()` → `previous()`" 完全同构（逐例对拍见 §4.3）。
- 重复当前行不需要内核能力：内核只暴露"上下界 + 方向"的游标（`open_bounded`），
  折返重复是纯 Java 状态机的事；多开一次游标恰恰是原 bug 的来源。
- 因此：**内核零改动、`GN_ABI_VERSION` 不动、不需要重建 `.so`**。

### 2.4 保留项核对

| 项 | 状态 |
|---|---|
| 批次 1 `0x35`/`0x7x` 门控（`isRoutableKeyType` + `refusesUnmappedKeyOrder`） | 未改，四入口原样 |
| `nativeWriter` 白名单 | 未改 |
| `GN_ABI_VERSION` | 未改 |
| RC-3 delete 回落 | 未做（`delete()` 仍抛 `UnsupportedOperationException`） |
| 索引值流 `NativeIndexFieldIterator` 折返语义 | 未改（仍给邻居行，既有用例 `testDirectionTurnaroundContinuesWithNeighbour` 不变） |

---

## 3. 新增测试

`NativeIndexRowStreamTest`（已有类，已有 `@BeforeClass` 的 DLL 门控与开关保存/还原）：

| 用例 | 覆盖 |
|---|---|
| `testPrimaryKeyTurnaroundRepeatsTheCurrentRow` | 区间流 `indexKeyIterator(0,1,3,true)`，脚本 up,up,up,down,down,up,down。先钉死 Java 结果 `[1001,1003,1002,1002,1003,1003,1003]`，再断言内核逐条相同，并断言 `unsupportedIterators()` 不增长（折返不算拒绝） |
| `testPrimaryKeySingleValueTurnaroundMatchesJava` | 单值流 `indexKeyIteratorBefore/After(0, value, pk)` 各 6 步正反折返。钉死 `before=[1002,1004,1004,1002,1002,1004]`、`after=[1002,1000,1000,1002,1002,1000]`；首步就是 `pk=1002` → 覆盖"起点停在请求行上"，并覆盖未找到该行时"落在应插入位置"（模型对拍里另有专门形状） |

拒绝路径（`0x35`/`0x7x` 仍回 Java）由批次 1 的 `NativeIndexRowRoutingTest` 覆盖，本批未改动、未放宽。

---

## 4. 本地证据（本沙箱真跑过的）

### 4.1 沙箱能力

`java/javac/gradle/make/gcc/cc` **均不存在**（`/usr/lib/jvm` 为空）；有 `cargo/rustc`。
因此 **Java 编译与 `:DB:test` 未验证**；本批未改 Rust，也不需要 `.so`。

### 4.2 交付物自检

| 项 | 结果 |
|---|---|
| `git diff --check` | 通过 |
| `git symbolic-ref -q HEAD` | `refs/heads/db46/batch2`（非 detached） |
| patch 前向应用 | 以 `git archive f66379a6` 展开的干净树为工作树，`git apply --check -p1` 通过；apply 后 `NativePrimaryKeyIterator.java` 与分支**逐字节相同** |
| `git bundle verify` | 通过：`refs/heads/db46/batch2 → 7c52e5ef`，**需要基线 `f66379a6`**（thin bundle，1 提交） |
| `cargo check --offline`（`native/ghidra-native`） | `Finished dev profile`（本批未改 Rust，仅证明基线可编译） |

### 4.3 语义差分对拍（无 JDK 的替代证据）

`evidence/rc2-turnaround-sim.py` 把两侧各写一个模型，直接照抄源码：

- **J**：`FieldIndexTable.PrimaryKeyIterator` + `Table.LongDurationFieldKeyIterator`（2 位状态机、构造函数
  `next()/previous()` 特判、`min/max` 边界、全反向特判 `startKey=最右叶末键`）；
- **N**：改后的 `NativePrimaryKeyIterator`（pending/lastBytes 折返、`BOUND_EXCLUSIVE` 重开，与
  `field_iter.rs` 的 `start_index`/`forward_verdict`/`backward_verdict` 等价）。

驱动：6 组随机行集（同值多行、正负混合）× 全部查询形状（全反向、区间正向/反向、`before/after` ×
`minPk/maxPk/指定 pk`、**不存在的起始值**）× 每组 200 条随机脚本（`N`=hasNext+next、`P`=hasPrevious+previous、
`n`/`p`=只探不取），逐条比较。

结果（`evidence/rc2-turnaround-sim.log`）：

```
COVERAGE: 90000 (row set x shape x script) comparisons
RESULT: PASS - java and native row sequences are identical
CONTROL: PASS - the batch-1 neighbour turnaround is detected as divergent
```

**控制组是关键**：把折返分支关掉（= 批次 1 的"给邻居"），同一 harness 立刻报
`java=[…] native=[…, EXHAUSTED-DOWN]` 不等，证明这套对拍能抓到本 bug。
测试里钉死的三组期望值也是用同一模型算出来再回填的（`sim.py` 可直接复算）。

---

## 5. 未验证项（CI 负责，不谎报）

1. **Java 编译**：3 个文件未编译。已逐个核对签名：`IndexField.getPrimaryKey()`、
   `Table.indexKeyIterator(int,Field,Field,boolean)`、`Table.indexKeyIteratorBefore/After(int,Field,Field)`、
   `DBTestUtils.createLongKeyTable/SINGLE_LONG`、`NativeIndexFieldIterator.unsupportedIterators()`，
   以及测试内复用的 `KeyIteratorSource`（同类已存在）均为包内/公开可用。
2. **`:DB:test` native 口径**：预期 `DBFixedKeyIndexedTableTest` 8→1（余 `:972` RC-3）、
   `DBIndexedTableTest` 22→15（余 `0x37` 13 + `:980` + `:1230`），`new=0`。
3. **SM**：本批不碰 `SoftwareModeling`，按既有口径应保持 `1196/0/0/4`。
4. **`:891`**（`testRecordIteratorDelete`）：`indexIterator(col)` 是纯 Java 路径，本批改动不可能影响它；
   它在 30 里说明另有机制（`0x37` 连带或 `deleteEntry` 维护），需要批次 3 或探针。

---

## 6. 拆分结论与建议（要你拍板，我没有自行扩范围）

| 类别 | 条数 | 处置 |
|---|---|---|
| RC-2 折返（本批已修） | 14 | 两表各 7 个 iterate 方法 |
| RC-1 残留 `0x37` | 13 | **建议追加批次 3** |
| RC-3 只读（`:972`、`:980`） | 2 | 按任务要求 3 不做 |
| RC-4 一致性（`:1230`） | 1 | 不做 |

**建议的批次 3（一行门控，与批次 1 同构）**，没有落在本批：

```java
public static boolean isRoutableKeyType(byte keyType) {
	int type = keyType & 0xff;
	if (type == 0x35 || type == 0x37) {     // + 0x37: IndexField(FixedField10, Long)
		return false;
	}
	return type < 0x70 || type > 0x76;
}
```

理由：与批次 1 完全同源（同一个 `KeyOrder` 缺口、同一个 `key_order_unmapped` 计数、同一条 Java 回退），
风险最低、可观测性不变；根治仍是 triage 步骤 4（内核补 `0x37`：尾部主键按有符号比）。
但它属于"改批次 1 的门控家族 + 扩 RC-1 覆盖面"，按规则要你批准后再动。

**可证伪点**（拿到 XML 或推一次就能确认我这套拆分对不对）：

1. 若当前 30 条里两个表各有 7 条落在 `:680`/`:687`（多方向块），则 RC-2 = 14 成立；
2. 若 `DBIndexedTableTest` 的 6 条 `:165` + 6 条 `:350/:359` 仍在，用
   `-Dghidra.db.nativeL2IndexRow.enabled=false` 跑一次该类：全绿 → 原生读路径（与 `0x37` 判断一致）；
3. 若 `:165` 在 `enabled=false` 下仍红，则不是原生路径问题，我上面的 `0x37` 归因要作废、另查。

---

## 7. 交付物

目录：`/trae/shared/agv2_b1c825bb5f69603613df9ac18fdb9add0043814d/db46-batch2/`

| 文件 | 说明 |
|---|---|
| `db46-batch2.patch` | `git format-patch`，基线 `f66379a6`，3 文件 |
| `db46-batch2.bundle` | thin bundle：`f66379a6..db46/batch2`（tip `7c52e5ef`），需已有基线 |
| `evidence/rc2-turnaround-sim.py` | 差分对拍 harness（J/N 双模型 + 控制组） |
| `evidence/rc2-turnaround-sim.log` | 对拍输出（PASS + 控制组检出） |
| `REPORT.md` | 本文件 |
| `SHA256SUMS.txt` | 上述文件的 sha256 |

复现：

```bash
git checkout -b db46/batch2 f66379a6feb957ebd9651e06aeb605802bb43592
git am /path/to/db46-batch2.patch          # 或 git fetch <bundle> db46/batch2
python3 evidence/rc2-turnaround-sim.py     # 语义对拍（无需 JDK/DLL）
```

回滚：`git revert 7c52e5ef`（或丢弃分支）。改动全在 DB 模块 Java 侧，无数据格式、无导出符号、无 ABI 影响。
