# `LS-6` ① npp 腿对拍证据（2026-12-20）

判据 ① 的 npp 单侧证据留档：六张表（四主表 + 两个索引兄弟）的 Java 腿 vs native 腿逐表 digest 差分对。
结论已落账于 `decision-log-da153-slices.md` **DA222**：**① 在 npp 侧已闭，只剩 shell32 腿；`LS-6` 仍不立项、`M1` 不开工**。

## 1. 运行出处

| 项 | 值 |
|---|---|
| CI run | <https://github.com/StandonJoyner/ghidra/actions/runs/50604385648> |
| artifact | `ls6-npp-pair`，**10,752,001 B** |
| run 结论 | **PASS**；pair 退出码 **0**（`pair-exit.txt`） |
| run 内 `git_head` | `f771869e328d5fcebfd9d951f9a05a5ead940c11`（`run-header.txt`） |
| 工具 | `docs/programdb/tools/ls6-npp/`（`run-ls6-npp-pair.sh` + `ls6_pair_diff.py`，见该目录 `README.md`） |

> `git_head` 是产生本次产物的 CI 检出提交，不是本证据入库的文档基线（`0326d493`）。

## 2. 语料与库（provenance）

| 项 | 值 |
|---|---|
| 语料 | npp **v8.9.8.1**，`notepad++.exe` **8,546,288 B** |
| 语料 sha256 | `c52c9ed2ec6d0b5b3f243b29f2124f98db56b6ba92bb42a9af2665709464b3cf`（与 DA218 pin 一致） |
| 库 | `…/build/ls6-npp/work/npp-proj/ls6npp.rep/idata/00/~00000000.db/db.1.gbf` |
| 库字节数 | **20,250,624 B**（`db-bytes=20250624`） |
| 库 sha256 | `c0b9e2ed4c74289f364980c301301a14b74032fca44052a9d8fd91b33e10495f` |
| `dbdump` sha256 | `5b9904732178b8d679b63e109d857a11373cd3f987cf8d990cf39c8cc24f928f` |

`.gbf` 与 `dbdump` 二进制**不入库**（可再生产物，且 `.gitignore` 已排除 `*.gbf`）；本节只留指纹。

## 3. 随目录入库的文件

| 文件 | 字节 | sha256 | 内容 |
|---|---:|---|---|
| `run-header.txt` | 638 | `86491ef22ce2e444ccfc4668d5902b71fc349e3c0ddedd471b6d4e7862efa4cd` | 仓库/工作目录、语料与库路径、语料与 `dbdump` 指纹、`git_head`、库文件 |
| `pair-exit.txt` | 12 | `82a64eea5efb7995eebdf47ccd0defa106845b143980ffc5401874950dbad961` | `pair_exit=0` |
| `pair-diff.txt` | 1,953 | `afb8b9362d6448614e45801c8e65822ccb3849b5e52cb956e47f5cd7ec22b757` | 逐表判定：`TABLE`/`ROWS`/`ABSENT` 行 + `SUMMARY` + `RESULT: PASS` |
| `verify-oracle.txt` | 190 | `b70c5c9ac8e4c660e6d3f477774bae90bd4e1f5e320e5b3fe3f4cf10edaa6b6e` | `dbdump --verify` 的 oracle（只含 `count>0` 的表） |
| `verify.txt` | 1,297 | `11f7e763be5c834c00c0171ee53ba80cc4810bbe15f1bc5ac4bf0fa521f4e9c3` | 带 provenance 头的 `dbdump --verify` 输出，`RESULT: PASS`、`# exit=0` |

## 4. 结果摘要

- `Function Data`：Java / native 各 **8,351 行**；`keyfnv=34bf8c80711cc210`、`bodyfnv=c4853941df22c443`
  两侧相同；`compared=8351`、`diffs=0`；`dbdump --verify` **PASS**（`count=8351`）。
- `Thunk Functions` / `Thunk Functions#0`：两腿各 **0 行**，判 **EMPTY**（只证空表形状，**不作行等价证据**）。
- `Function Tags` / `Function Tag Map` / `Function Tag Map#0`：两侧 **ABSENT**（惰性建表未触发，只证不存在）。
- `SUMMARY tables=6 match=1 empty=2 absent=3 diff=0 presence_diff=0 no_leg=0 rows_compared=8351 row_diffs=0 expect_drift=0`
  → `RESULT: PASS`。

## 5. 被体积省略的 5 个大文件

下列文件在 artifact `ls6-npp-pair`（10,752,001 B）内，因体积未随本目录入库；需要时从该 run 的 artifact 取回，
或按 `docs/programdb/tools/ls6-npp/README.md` §6 在 `build/ls6-npp/` 复跑重建（产物同名）：

1. `java-leg-raw.txt` — Java 腿 `analyzeHeadless` 原始日志（未归一化）
2. `java-leg-norm.txt` — 去掉 `INFO  <Script>.java> … (GhidraScript)` 前后缀后的日志
3. `java-digest.txt` — Java 腿证据行（`DIGEST` / `ABSENT` / `ROW` 等）
4. `java-rows.txt` — Java 腿逐行 dump（`ROW` 行）
5. `native-rows.txt` — native 腿逐行 dump（`dbdump --tables`）

> 清单按 `run-ls6-npp-pair.sh` 的产物命名与写盘点列出；小体积的 `expect.txt`、`native-digest.txt`、
> `native-list.txt` 同属该次运行产物，本目录按落点要求只收 5 个小文本，未重复收录。

## 6. 边界

1. 本目录只证 **npp 单侧**；`①` 整条仍判未闭（shell32 语料未 pin、无证据），不得据此宣称 `LS-6` 立项或 `M1` 可开工。
2. `EMPTY`/`ABSENT` 不构成行等价证据；标签两表的行等价只能靠 `M2` 构造负载。
3. 判据不用整文件 sha / 固定 `bytes` 作门禁（DA218：`.gbf` 无字节级确定性）；此处 `db-sha256` 只作 provenance。
