# `ls5d-m2-interop`：`D4` 跨引擎互读汇总

范围：§4.2.2 `D4`（依据 commit `794a6ccc0d`）。分母
`(4 表 + 2 张 #0) × 2 方向 × 2 语料 = 24`，实测 **24/24 PASS**。

## 方向 A（12/12 PASS）：`native` 写 → `switchoff` 重开 → Java 逐行逐字段

- 6 标签 × 2 语料；`native` in-JVM digest 与 `switchoff` 重开 Java digest 逐字节同。
- 行转储 `rows-*.txt` 与 `read-rows-*.txt` 逐字节同：4 张主表 + 2 张 `#0` 全部
  `diff` 为空。
- Java 读数取 in-JVM（不另落盘 oracle）。

## 方向 B（12/12 PASS）：`java` 写 → `dbdump --verify`

`npp`/`node` 的 `verify.txt` 均为：

```
VERIFY Default Settings PASS count=4
VERIFY Default Settings Names PASS count=4
VERIFY Instance Settings PASS count=4
VERIFY Instance Settings Names PASS count=4
VERIFY Default Settings#0 PASS count=4
VERIFY Instance Settings#0 PASS count=4
RESULT: PASS
```

`verify.exit=0`。oracle 为 `java` 腿 in-JVM `DIGEST` 行。
