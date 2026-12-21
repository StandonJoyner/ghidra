# LS-8 M1-B 两腿：PowerShell 脚本的 bash 移植说明

交付的 `docs/programdb/tools/run-ls8-reloc-pair.ps1`（256 行）与它调用的
`docs/programdb/tools/verify-rawkey-read.ps1`（193 行）是 Windows 口径：`\` 路径拼接、
默认 `dbdump.exe` / `analyzeHeadless.bat`、并用 `powershell -File` 再起一层子进程。
在 Linux runner 上原样跑不通，故按脚本逻辑逐段移植为
`docs/programdb/tools/ls8-m1b/run-ls8-reloc-pair.sh`，判定规则不变：

1. 两腿只差五个 native 开关（`nativeBufferMgr` / `nativeManaged` / `nativeTable` /
   `nativeL2IndexRow` / `nativeRelocationRowCodec`），DLL 属性四个 + `-Xmx6g` +
   `--enable-native-access=ALL-UNNAMED` 与 ps1 一致；
2. 每腿三步：`RelocationReadTrace.java`（要求 `RESULT: PASS`）→
   `TableRawDigest.java storedkeys Relocations`（要求 `RESULT: PASS`，drop `count=0`，
   前后比对 `.gbf` sha256 未变）→ `TableDigest.java Relocations`；
3. 两个 oracle 都带 provenance（`# db basename=… bytes=… fnv=… sha256=… produced=… by=…`），
   由 `dbdump --verify` 判定，**只看退出码**；另外要求 stdout 里出现 oracle 的 db sha256；
4. 两腿 `read-trace.txt` 去首行（`LEG`）后逐字节比较；两腿 `rawkey-oracle.txt` 的 `DIGEST`
   行逐字节比较。

与 ps1 的逐项差异（只有这些）：

| ps1 | 本移植 | 原因 |
|---|---|---|
| `Join-Path` + `\` 默认路径 | 参数全显式传入（`HEADLESS`/`DBDUMP`/`DLL`/`SCRIPTS`） | Linux 下 `..\..\..` 不是路径分隔符 |
| `Invoke-Process` + `ProcessStartInfo` | 直接 `"$HEADLESS" ... >log 2>&1` | bash 无等价 API |
| `powershell -File verify-rawkey-read.ps1` | 内联同一流程（index oracle 段） | Linux 上没有 `powershell` 可执行 |
| 只设 `GHIDRA_JAVA_OPTIONS` | 同时设 `GHIDRA_JAVA_OPTIONS` 与 `GHIDRA_HEADLESS_JAVA_OPTIONS` | headless 走 launch.sh，两个名字历史上都被用过；同一串值，不改变语义 |
| `Compare-Object` 兜底 | `diff -u` + `cmp` | 文本比较；`cmp` 才是逐字节判据 |
| `Get-FileHash` | `sha256sum` | 等价 |
| `$Matches` 正则取 `dbdump --identity` | `[[ =~ ]]` + `BASH_REMATCH` | 等价 |

判定口径没有任何放宽：trace/oracle 不等即 exit 1，任一 `dbdump --verify` 非 0 即 exit 1。

## 两腿开关口径（与交付 ps1 的唯一语义差异）

交付 ps1 的 `Set-Leg $false` 把 **`nativeBufferMgr` 也关掉**（`run-ls8-reloc-pair.ps1:92-97`），
该配置在本仓库物理上打不开程序（run 50673952077 实测）：

```
Caused by: java.lang.UnsupportedOperationException: T1: native memory runtime unavailable
  (no native buffer manager or kernel view); the Java memory fallback was removed (C7)
	at ghidra.program.database.mem.MemoryMapDBBase.requireNativeMemRuntime(MemoryMapDBBase.java:275)
	at ghidra.program.database.mem.MemoryMapDBBase.<init>(MemoryMapDBBase.java:223)
```

根因：`ghidra.db.nativeBufferMgr.enabled=false` 时 BufferMgr 走 Java 平面，
`BufferMgr.getNativeHandle()` 返回 0（`BufferMgr.java:429-434` 注释即 "0 when this manager uses
the Java implementation"），而 `MemoryMapDBBase.requireNativeMemRuntime()` 在**构造期**要求
`getNativeBufferMgrHandle() != 0`（`MemoryMapDBBase.java:270-278`）。C7（DA196）之后没有 Java
内存引擎，所以「五个开关全 false」这条腿不存在。

第二个同类根因（run 50676323570 实测，`nativeBufferMgr=true` 但 `nativeManaged=false`）：

```
WARN L0 native BufferMgr: LocalManagedBufferFile sources are not supported by the S1 native
kernel (no change-map support) - this instance falls back to Java BufferMgr (BufferMgr)
```

L0 自己退回 Java BufferMgr，`getNativeHandle()` 又变 0，构造期同样硬失败。所以
`nativeManaged` 也属于原生内存栈、不能分腿。

第三个同类根因（run 50678579120 实测，`nativeBufferMgr`/`nativeManaged` 均 true、
`nativeTable=false`）：

```
INFO  L1 native memory view ACTIVE ... abi=0x10006 (NativeMemoryView)
ERROR getDomainObject failed (ProgramContentHandler) java.lang.NullPointerException:
  Cannot invoke "java.util.List.sort(java.util.Comparator)" because "list" is null
	at java.base/java.util.Collections.sort(Collections.java:145)
	at ghidra.program.database.mem.MemoryBlockDBBase.refresh(MemoryBlockDBBase.java:236)
	at ghidra.program.database.mem.MemoryMapDBAdapterV3Base.refreshMemory(MemoryMapDBAdapterV3Base.java:158)
```

`MemoryMapDBAdapterV3Base.refreshMemory` 传进 `refresh()` 的 `subBlockMap.get(key)` 为 null
（`nativeTable=false` 时子块表没有任何行进入该 map），`refresh()` 第 236 行直接
`Collections.sort(list)`。即 **`nativeTable` 也是构造期必需项**。

结论（DA 裁决）：`nativeBufferMgr` / `nativeManaged` / `nativeTable` 是「程序能不能打开」的
构造前提，**不当作可测变量**；两腿只在 LS-8 真正要测的两层上分：
`nativeL2IndexRow` 与 `nativeRelocationRowCodec`。

- java 腿：`nativeBufferMgr=true, nativeManaged=true, nativeTable=true,
  nativeL2IndexRow=false, nativeRelocationRowCodec=false`
- native 腿：五个全 `true`
- 其余全部相同；此外脚本与 ps1 的判定规则完全一致（trace 逐字节、oracle 逐字节、`dbdump --verify` 退出码）。

第四个实测（run 50680975274，`nativeBufferMgr`/`nativeManaged`/`nativeTable` 均 true，
只关 `nativeL2IndexRow` 与 `nativeRelocationRowCodec`）：仍在同一处失败。

```
INFO  L1 native table ACTIVE ... abi=0x10006 (NativeTableStorage)
INFO  L1 native memory view ACTIVE ... abi=0x10006 (NativeMemoryView)
ERROR getDomainObject failed (ProgramContentHandler) java.lang.NullPointerException:
  Cannot invoke "java.util.List.sort(java.util.Comparator)" because "list" is null
	at ghidra.program.database.mem.MemoryBlockDBBase.refresh(MemoryBlockDBBase.java:236)
	at ghidra.program.database.mem.MemoryMapDBAdapterV3Base.refreshMemory(MemoryMapDBAdapterV3Base.java:158)
```

即这两个开关里至少一个同样是构造期必需项，`-process` 连程序都打不开，脚本因此在 java 腿第一步失败，
两腿 trace / oracle / `dbdump --verify` 一条都没产生。按 DA 指示未再继续收窄。

第五个实测（run 50682250922，只关 `nativeRelocationRowCodec`，其余四个全 true）：**NPE 仍在同一处**。

```
INFO  L0 native buffer manager ACTIVE ... abi=0x10006
INFO  L0 native BufferMgr ACTIVE (Java-side planes: parameters, pre-cache and recovery; B1 managed change-maps use the native backend)
INFO  L1 native table ACTIVE ... abi=0x10006 (NativeTableStorage)
INFO  L1 native chained buffer ACTIVE ... abi=0x10006 (NativeChainedBackend)
INFO  L1 native memory view ACTIVE ... abi=0x10006 (NativeMemoryView)
ERROR getDomainObject failed (ProgramContentHandler) java.lang.NullPointerException:
  Cannot invoke "java.util.List.sort(java.util.Comparator)" because "list" is null
	at java.util.Collections.sort(Collections.java:145)
	at ghidra.program.database.mem.MemoryBlockDBBase.refresh(MemoryBlockDBBase.java:236)
	at ghidra.program.database.mem.MemoryMapDBAdapterV3Base.refreshMemory(MemoryMapDBAdapterV3Base.java:158)
```

结论：`nativeRelocationRowCodec` 同样是构造前提。五个开关里**没有一个是可安全分腿的变量**——
当前代码上「Java 读路径 vs 原生读路径」这一对不可构造，M1-B 的契约需要退回重写。
（LS-8 的读侧判据只能改用 A12 那种「同一份 .gbf 上的 Java 表解码 vs Rust 解码」形态。）

## 落账用：五次实测表（开关 / 结果 / 证据）

| # | 两腿差异（java 腿关掉的开关） | 结果 | run |
|---|---|---|---|
| 1 | `nativeBufferMgr`（交付 ps1 原样，五个全 false） | `getNativeHandle()==0` → `UnsupportedOperationException: T1: native memory runtime unavailable ... Java memory fallback was removed (C7)`（`MemoryMapDBBase.java:275`，构造期） | 50673952077 |
| 2 | `nativeManaged`（+ 1 已钉 true） | `WARN L0 native BufferMgr: LocalManagedBufferFile sources are not supported by the S1 native kernel (no change-map support) - this instance falls back to Java BufferMgr` → handle 又为 0 → 同上异常 | 50676323570 |
| 3 | `nativeTable`（+ 1、2 已钉 true） | `NullPointerException: Cannot invoke "java.util.List.sort(...)" because "list" is null` at `MemoryBlockDBBase.refresh:236` ← `MemoryMapDBAdapterV3Base.refreshMemory:158`（`subBlockMap.get(key)==null`） | 50678579120 |
| 4 | `nativeL2IndexRow` + `nativeRelocationRowCodec` | 同 #3 的 NPE（同一调用栈） | 50680975274 |
| 5 | 仅 `nativeRelocationRowCodec`（其余四项全 true） | 同 #3 的 NPE（同一调用栈） | 50682250922 |

结论：**五个开关全部是「程序能不能打开」的构造前提**，任何一个关掉都会让 `-process` 在
`ProgramDB.initManagers → MemoryMapDBBase.setDomainObjectBody → reloadAll` 阶段失败，
因此用全局开关构造「Java 读腿」这条路在当前代码上不可行（M1-B 原口径作废）。

替代口径（DA 裁决，待内核出接缝件后执行）：同一份 `.gbf` 上，
「Java 侧 relocation 行解码」对「原生 relocation 行解码」，Java 腿走 `RelocationDBAdapter` 里
db 包内可见的测试用强制分支（`Table.setStorageForTest(null)` 一类既有钩子），
不再依赖全局开关——形态与 A12 的读路径对一致。


## 更正（DA 裁决，run 50688603039）

上面五次实测的结论**被推翻**：NPE 不是开关造成的，是**坏结构根**造成的。修根（PR #40，
`d389de4f` → master `693e0171`）之后，在重新导入的健康库上 `reopen-two-off`
（`nativeL2IndexRow` + `nativeRelocationRowCodec` 关、其余三项开）**正常打开**：
`MEMROW blocks=8 subs=13 parentKeys=8 orphanBlocks=0 blocksRoot=5355 subsRoot=5356`，
与 import 逐字段相同，退出码 0，三腿 `ERROR|Exception` 计数均为 0。

因此 M1-B 回到原口径，本目录脚本的 `set_leg()` 也据此改成：

- java 腿：`nativeBufferMgr`/`nativeManaged`/`nativeTable` = true，
  `nativeL2IndexRow` = false，`nativeRelocationRowCodec` = false
- native 腿：五个全 true
- 其余（trace 逐字节、oracle 逐字节、两次 `dbdump --verify` 退出码）判定不变

`nativeBufferMgr`/`nativeManaged`/`nativeTable` 仍固定为 true，理由与上面第 1、2 条实测一致
（它们确实无法在 C7 之后关掉）。

## 移植偏差（新增，run 50689863009 实测）

交付 ps1 的第 116-118 行从 **headless 的 stdout** 里找 `RESULT: (PASS|FAIL)`，
但 `RelocationReadTrace.write()` 的 RESULT 行**只写进 trace 文件**（`write()` 不做 println），
所以这个判据在任何平台上都不会成立（ps1 会在这一行抛
`RelocationReadTrace did not report RESULT: PASS`）。本移植改为从 trace 文件读取同一行
（失败时才回退看日志），判据本身仍是 `RESULT: PASS`，未放宽。

实测证据：该行 run 的 java 腿 trace 末行即
`RESULT: PASS size=83064 full=83064 setfull=83064 sethalf=41533 points=82995`。

## 判据补充：派生自检行 `TRACE-FNV`（DA 裁决，run 50694557095）

node 腿首轮全量跑完（run 50694557095）后发现：两腿 `read-trace.txt` 各 290,666 行，
去掉首行 `LEG` 后各 290,665 行，`cmp` 在 **byte 25337707, line 290664** 处不同，
差异只有一对行：

```
@@ -290661,5 +290661,5 @@
 POINT 1451c16b0 n=1 has=true rows=18b6d1dc21248869 after=null
 POINT-COUNT n=82995 fnv=251b7482b0e28f92
 AFTER-BEFORE from=140000000 to=141dac000
-TRACE-FNV a31c7ccae195c16e
+TRACE-FNV 2a9e50e7e53a507c
 RESULT: PASS size=83064 full=83064 setfull=83064 sethalf=41533 points=82995
```

归因（实测坐实，非推测）：`RelocationReadTrace.write()` 只把 `RESULT`/`TRACE-FNV` 排除出
`traceFnv`，**`LEG` 行计入**；两腿 LEG 必然不同，故 `TRACE-FNV` 必然不同。用 artifact 里
两条 trace 逐行重算 FNV-1a（排除 `RESULT`/`TRACE-FNV`）得到
`java a31c7ccae195c16e` / `native 2a9e50e7e53a507c`，与文件内打印值逐一相同——
即除 LEG 行外的 290,664 行逐字节相同，两个 `TRACE-FNV` 都能由「相同数据行 + 各自 LEG」精确复现。

**判据补充（自本版脚本起生效）**：

1. 比对两腿 trace 时**排除派生自检行 `TRACE-FNV`**（其余行仍需逐字节相同）；
2. 另以「排除 `RESULT`/`TRACE-FNV` 后逐行重算 FNV-1a」作覆盖证据：每腿打印值必须能被重算值复现，
   且「再排除 `LEG` 行」后的 data-only FNV 两腿必须相等（见 `evidence/<tag>/trace-fnv.txt`）。

这是交付 ps1 的**第三处缺陷**：`run-ls8-reloc-pair.ps1:208-210` 只 `Select-Object -Skip 1`
就把两腿全文按字符串比较，因此只要 `LEG` 不同，`TRACE-FNV` 必然不等，该判据在其原平台也永远
不可能 PASS（前两处为 RESULT 来源、DIGEST 的 ` (GhidraScript)` 后缀/空白）。

## 落账：node 腿 M1-B 两腿对（run 50694557095，head `cfc3932a`）

| 判据 | 实测 | 结论 |
|---|---|---|
| trace 行数 | `java=290666`、`native=290666`（含 LEG）；去 LEG 后各 290,665；排除 TRACE-FNV 后各 290,664 | — |
| trace 差异 | `diff` 仅 1 个 hunk、1 对行，即 `TRACE-FNV`；`cmp` 首个不同字节 25337707 = 该行十六进制 | 数据面相同 |
| TRACE-FNV 覆盖 | 重算 java `a31c7ccae195c16e`、native `2a9e50e7e53a507c`，与打印值一致；data-only 两腿相同 | PASS |
| oracle | 两腿 `DIGEST Relocations#0 count=83064 keyfnv=75a1baf87e22da9a bodyfnv=cbf29ce484222325` | MATCH |
| `dbdump --verify` | 每腿 main + index 共 4 次，均 `exit: 0`；`VERIFY Relocations PASS count=83064`、`VERIFY Relocations#0 PASS count=83064` | PASS |
| 83,064 | `SIZE n=83064`；`RESULT: PASS size=83064 full=83064 setfull=83064 sethalf=41533 points=82995` | PASS |
| db / dll | `db-sha256=82f6902c…e0e735`（170,672,128 B）两腿相同；`dll-sha256=5b9a6a27…e1da125`；两侧 `abi=0x10006` | PASS |

## 落账：node + npp 两腿对（run 50697031791，head `02aeaa5e`，补丁前）

本 run 起脚本执行上面的「判据补充」：比较时排除 `TRACE-FNV`，另加逐行重算覆盖。

| 判据 | node.exe | notepad++.exe |
|---|---|---|
| trace 行数（含 LEG、TRACE-FNV） | java=290,666 / native=290,666 | java=46,320 / native=46,320 |
| 排除 `TRACE-FNV` 后 `cmp` | 相同，290,664 行 | 相同，46,318 行 |
| 重算（排除 RESULT/TRACE-FNV） | java `a31c7ccae195c16e` / native `2a9e50e7e53a507c`，与打印值一致 | java `80927e671e15afd3` / native `259ff0967f257b65`，与打印值一致 |
| data-only FNV（再排除 LEG） | 两腿均 `27533773718cf345` | 两腿均 `2c8fef0f01515150` |
| oracle `DIGEST` | `Relocations#0 count=83064 keyfnv=75a1baf87e22da9a bodyfnv=cbf29ce484222325` 两腿相同 | `Relocations#0 count=13234 keyfnv=28b61b734d36fe2d bodyfnv=cbf29ce484222325` 两腿相同 |
| `dbdump --verify` | 4 次 `exit: 0`，`VERIFY Relocations PASS count=83064`、`#0 count=83064` | 4 次 `exit: 0`，两份均 `count=13234` |
| 行数核对 | `SIZE n=83064`；`RESULT: PASS size=83064 full=83064 setfull=83064 sethalf=41533 points=82995` | `SIZE n=13234`；`RESULT: PASS size=13234 full=13234 setfull=13234 sethalf=6618 points=13224` |
| db / dll | `994562a9…f20d59`（170,672,128 B）两腿相同 | `f937365e…bc9497`（20,250,624 B）两腿相同；`dll-sha256=5b9a6a27…e1da125` |

两 tag 均 `pair_exit=0`、`read-trace: MATCH`、`rawkey-oracle: MATCH`、`RESULT: PASS`。

## 检查点补丁：`traceFnv` 排除 `LEG`（PR #41，run 50698156397 验证）

`RelocationReadTrace.write()` 增加一个条件：`line.startsWith("LEG")` 也不计入 `traceFnv`。
trace 内容一行未动，只改自检哈希的输入集合；此后两腿可直接比 `TRACE-FNV`。

补丁后实测（run 50698156397，两 tag 同时跑）：

```
node  TRACE-FNV java  printed=27533773718cf345 no_derived=a31c7ccae195c16e data_only=27533773718cf345
node  TRACE-FNV native printed=27533773718cf345 no_derived=2a9e50e7e53a507c data_only=27533773718cf345
npp   TRACE-FNV java  printed=2c8fef0f01515150 no_derived=80927e671e15afd3 data_only=2c8fef0f01515150
npp   TRACE-FNV native printed=2c8fef0f01515150 no_derived=259ff0967f257b65 data_only=2c8fef0f01515150
```

即两腿 `printed` 已相等且等于 data-only FNV；`read-trace: MATCH`（node 290,664 行 / npp 46,318 行）、
oracle、两次 `dbdump --verify` 与行数核对全部与上一 run 相同。
