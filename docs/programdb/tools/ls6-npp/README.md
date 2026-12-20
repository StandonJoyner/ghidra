# `LS-6` npp 腿对拍工具（归档）

`LS-6`（Function 域）判据 ① 的 npp 腿复跑工具：同一份 `.gbf` 上，Java 读路径（`analyzeHeadless` +
`TableDigest.java` / `TableRawDigest.java` / `SymbolRowDump.java`）与 native 读路径（`dbdump`）各出一份
逐表 digest，由 `ls6_pair_diff.py` 对齐判定，再由 `dbdump --verify` 以退出码作最终门禁。

- 结果落账：`decision-log-da153-slices.md` **DA222**（`LS-6` ① npp 腿已闭，只剩 shell32 腿）。
- 本次运行的证据：`docs/programdb/evidence/ls6-npp/20261220-npp-pair/`（`MANIFEST.md` 有 run 链接与文件清单）。
- 状态口径不变：`LS-6` **仍不立项**、`M1` **未开工**；npp 单侧结果不得外推到 shell32。

## 1. 文件

| 文件 | 作用 |
|---|---|
| `run-ls6-npp-pair.sh` | 编排：预检 → 语料 pin 校验 → Java 腿导入 + 三个脚本 → 定位 `.gbf` → native 腿 → 差分 → `dbdump --verify` |
| `ls6_pair_diff.py` | 逐表判定（digest 对齐 + 逐行比对 + 生成 verify oracle + 退出码），口径见其 `--help` 与文件头 |
| `HARNESS-CHANGES.diff` | 相对交付前脚本的两处修复（见 §5） |
| `README.md` | 本文件 |

两个脚本按原样归档，**字节未改**（sha256 见 §7）；因此它们仍保留「运行期放在 `<repo>/build/ls6-npp/`」的路径假设。

## 2. 语料 pin（脚本内硬校验，不降级）

- npp **v8.9.8.1**：zip `beddf554…f225f414`
- `notepad++.exe` **8,546,288 B**
- sha256 `c52c9ed2ec6d0b5b3f243b29f2124f98db56b6ba92bb42a9af2665709464b3cf`（与 DA218 pin 一致）

字节数或 sha256 不符时脚本直接 `FAIL`（exit 1），不会换语料或放宽判据。

## 3. 三个变量

| 变量 | 含义 | 要求 |
|---|---|---|
| `GHIDRA_HOME` | Ghidra 发行版根目录 | `$GHIDRA_HOME/support/analyzeHeadless` 可执行 |
| `CORPUS` | npp v8.9.8.1 的 `notepad++.exe` 路径 | 必须命中 §2 的字节数与 sha256 |
| `DBDUMP` | native 读路径二进制 | `<repo>/native/ghidra-native` 下 `cargo build --release --bin dbdump` 的产物，可执行 |

另需 PATH 上有 `java`（JDK 25）、`python3`、`sha256sum`、`find`、`sort`、`tail`、`grep`。
预检缺任何一项即 `BLOCKED env-gap`（exit 3），不产出任何 digest。

## 4. 退出码

| 退出码 | 含义 |
|---:|---|
| `0` | `PASS`：至少 1 张表 `MATCH`，且 0 个 `DIFF`/`PRESENCE_DIFF`/`NO_LEG`、0 行差、0 pinned 行数漂移，`dbdump --verify` 也 exit 0 |
| `1` | `FAIL`：证据不等价、行数漂移，或 `dbdump --verify` 非 0 |
| `3` | `ENV-GAP`：缺件（变量未设/不可执行/工具缺失），**未跑**，不是判据结论 |

`ls6_pair_diff.py` 自身另有 `2=用法/解析错误`；编排脚本只把它并入 `1`。

判定语义：`MATCH`（两侧 `count>0` 且 `count`/`keyfnv`/`bodyfnv` 全等）是**唯一**的行等价证据；
`EMPTY`（两侧 0 行）只证空表形状，`ABSENT`（两侧都无该表）只证不存在，二者都**不作行等价证据**；
两侧全 `ABSENT` 必判 `FAIL`。

## 5. 发行版前置（否则 headless 一建程序即失败）

C7（DA196）已删除 switch-on 的 Java 回退，产品默认走原生。发行版必须：

1. **自带内核 `.dll`**（与源码树 ABI 一致的构建产物）；
2. 在 `support/launch.properties` **追加** `nativeBufferMgr` / `nativeManaged` / `nativeMem` 三个属性。

缺任一条件，`analyzeHeadless` 在建程序阶段即报 native memory unavailable，Java 腿拿不到 digest，
脚本会以 `FAIL`（不是 `ENV-GAP`）停下。本目录只登记该前置，不改发行脚本与 `launch.properties`。

`HARNESS-CHANGES.diff` 另记两处**交付脚本**层面的修复（真实环境必撞，不是产品缺陷）：

1. `rm -rf "$PROJ"` 之后补 `mkdir -p "$PROJ"`——`DefaultProjectManager.createProject()` 要求目录已存在，
   否则抛 `Directory not found: <project location>`；
2. Java 腿日志前缀归一化——该构建把脚本 `println` 记成
   `INFO  <Script>.java> <line> (GhidraScript)`，未归一化时锚定 `grep` 一行都匹配不到。

## 6. 归档位置与复跑路径（重要）

脚本按「位于 `<repo>/build/ls6-npp/`」编写：

- `REPO=$(cd "$(dirname "$0")/../.." && pwd)`；
- `DIFF_TOOL="$REPO/build/ls6-npp/ls6_pair_diff.py"`（**不可用环境变量覆盖**）；
- `WORK=${WORK:-$REPO/build/ls6-npp/work}`。

本目录是**只读留档**，直接在此执行会把 `REPO` 解析成 `docs/programdb` 并找不到 `DIFF_TOOL`。
复跑时把两个脚本原样复制到 `<repo>/build/ls6-npp/`（该目录被 `.gitignore` 忽略、不入库），再：

```bash
cargo build --release --bin dbdump --manifest-path native/ghidra-native/Cargo.toml
GHIDRA_HOME=/path/to/ghidra_dist \
CORPUS=/path/to/notepad++.exe \
DBDUMP=$PWD/native/ghidra-native/target/release/dbdump \
build/ls6-npp/run-ls6-npp-pair.sh
```

产物落在 `build/ls6-npp/work/`：`run-header.txt`、`java-digest.txt`、`java-rows.txt`、`native-list.txt`、
`native-digest.txt`、`native-rows.txt`、`verify-oracle.txt`、`verify.txt`、`pair-diff.txt`、`expect.txt`。

## 7. 归档文件 sha256

| 文件 | sha256 |
|---|---|
| `run-ls6-npp-pair.sh` | `94dd0588707291982b086b58fae923ab2dcf40463fa21fc299da1c6990fe09fc` |
| `ls6_pair_diff.py` | `6c4da912b6fac1f01fd2845aab99d5e1d29d74ae18934f4f6ad807e45a5a897f` |
| `HARNESS-CHANGES.diff` | `9197d6092c9b285bbd5f974da5f298c4d3901371338df3ec5e2b335739fb6463` |

## 8. 本次 npp 腿结果（摘要）

`Function Data` 两腿各 8,351 行、`keyfnv=34bf8c80711cc210`、`bodyfnv=c4853941df22c443`、`compared=8351`/`diffs=0`；
`Thunk Functions`(+`#0`) 两腿 0 行 `EMPTY`；标签三表两侧 `ABSENT`；
`SUMMARY tables=6 match=1 empty=2 absent=3 diff=0 presence_diff=0 no_leg=0`；`dbdump --verify` PASS。
逐条读数见 `docs/programdb/evidence/ls6-npp/20261220-npp-pair/pair-diff.txt` 与 `verify.txt`。
