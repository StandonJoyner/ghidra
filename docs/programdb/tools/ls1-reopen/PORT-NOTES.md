# LS-1 reopen-roots：ps1 → bash 移植说明（scratch 用）

来源：`docs/programdb/tools/run-ls1-reopen-roots.ps1`（内核交付，默认 Windows 口径）。
本目录的 `run-ls1-reopen-roots.sh` 是 Linux CI 上的等价件，判定规则不变：

| 项 | ps1 | 本移植 |
|---|---|---|
| 构建 | `gradlew.bat :DB:jar :SoftwareModeling:jar --offline` | 由 workflow 先 `buildGhidra` 全量构建，脚本不再自建（`-SkipBuild` 等价） |
| headless | `analyzeHeadless.bat` | `$DIST/support/analyzeHeadless` |
| DLL | `Ghidra\Framework\DB\build\os\win_x86_64\ghidra_native.dll` | `$DIST/Ghidra/Framework/DB/os/linux_x86_64/ghidra_native.dll`（构建产物 `libghidra_native.so` 装过去，并把 sha 写进 `DB.jar`） |
| 语料 | `C:\Windows\System32\notepad.exe` | `node.exe`（node v22.24.0 win-x64，sha `f691be79…ca825`，与 A12/B3 同一 pin） |
| 探针 | `-scriptPath <repo>\Ghidra\Framework\DB\ghidra_scripts -postScript MemRowCounts.java` | `-scriptPath $DIST/Ghidra/Framework/DB/ghidra_scripts`，同一个 `MemRowCounts.java` |
| 三腿 | import / reopen-all-on / reopen-two-off | 完全一致（`-noanalysis`，两次重开加 `-readOnly`） |
| 判据 | 每腿 exit=0、出现 `MEMROW` 行、`blocks`/`subs` 与 import 相同 | 相同，另外**显式判 `orphanBlocks=0`**（ps1 只在探针内部对 orphan 抛异常，本移植在汇总里再判一次） |

开关口径与 ps1 一致，未做任何增删：

```
COMMON  = nativeBufferMgr=true, nativeManaged=true, nativeTable=true
ALL_ON  = COMMON + nativeL2IndexRow=true  + nativeRelocationRowCodec=true
TWO_OFF = COMMON + nativeL2IndexRow=false + nativeRelocationRowCodec=false
```

差异仅限路径/外壳层面，没有放宽任何判定。
