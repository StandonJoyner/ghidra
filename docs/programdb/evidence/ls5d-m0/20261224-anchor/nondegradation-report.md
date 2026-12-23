# LS-5d 非退化锚点复跑（C6）

- 锚点定义出处：docs/programdb/design/l2-slice-datatype-settings-design.md §2.5 row 4 / §4.2 C6 (HEAD record: DB 643/0/0/30, SM 1225/0/0/4; DA220 historical 641/0/0/30 and 1196/0/0/3 are history only)
- 口径：native 口径 `native-mem.init.gradle` + `native-table-module.init.gradle`，同一 Gradle 调用运行 `:DB:test` 与 `:SoftwareModeling:test`。
- 命令：`./gradlew --console=plain --continue -I docs/programdb/tools/native-mem.init.gradle -I docs/programdb/tools/native-table-module.init.gradle :DB:test :SoftwareModeling:test`（Gradle exit=0，只作记录，判定看 JUnit XML）。
- 归一化：none: C6 compares integer counts/failure sets; no PAD-ONLY or digest normalization applies; skipped is recorded by name, not folded into failures。

## 锚点常量与来源

来源：`docs/programdb/design/l2-slice-datatype-settings-design.md` §2.5 第 4 步、§4.2 `C6`、§7.2 第 5 步。HEAD 记录锚点 `DB 643/0/0/30`、`SM 1225/0/0/4`；DA220 历史值 `641/0/0/30`、`1196/0/0/3` 仅作历史，不作判据。

| 套件 | 锚点常量 (takes/failures/errors/skipped) | 实测值 | 失败集 new/gone | 判定 |
|---|---|---|---|---|
| :DB:test | 643/0/0/30 | 645/0/0/30 (classes=54, files=54) | 0/0 | PASS |
| :SoftwareModeling:test | 1225/0/0/4 | 1236/0/0/4 (classes=140, files=140) | 0/0 | PASS |

## 真读到 vs 退化通过（native 激活自证）

- 构建的 `libghidra_native.so` sha256：`a0e35f15aaf9b628bf78846d9aaf955a1c2acc86db9efd87173708e918e70ba8`
- DB 模块 `ghidra_native_build.properties`：`a0e35f15aaf9b628bf78846d9aaf955a1c2acc86db9efd87173708e918e70ba8`（一致性检查见下）
- SoftwareModeling 模块 `ghidra_native_build.properties`：`a0e35f15aaf9b628bf78846d9aaf955a1c2acc86db9efd87173708e918e70ba8`
- init 脚本日志：native memory gate 2 行、native table gate 1 个唯一路径。
- `SettingsNativeRowSwitchTest`：#89 开关骨架新增用例：{'tests': 10, 'failures': 0, 'errors': 0, 'skipped': 0}

| 检查项 | 结果 | 细节 |
|---|---|---|
| native_dll_hash_matches_db_resources | PASS | `so=a0e35f15aaf9b628bf78846d9aaf955a1c2acc86db9efd87173708e918e70ba8 db_props=a0e35f15aaf9b628bf78846d9aaf955a1c2acc86db9efd87173708e918e70ba8` |
| native_dll_hash_matches_sm_resources | PASS | `so=a0e35f15aaf9b628bf78846d9aaf955a1c2acc86db9efd87173708e918e70ba8 sm_props=a0e35f15aaf9b628bf78846d9aaf955a1c2acc86db9efd87173708e918e70ba8` |
| gradle_native_memory_gate_logged | PASS | `lines=2 hashes=['a0e35f15aaf9b628bf78846d9aaf955a1c2acc86db9efd87173708e918e70ba8']` |
| gradle_native_table_gate_logged | PASS | `lines=2 paths=['/home/runner/work/ghidra/ghidra/Ghidra/Framework/DB/build/os/win_x86_64/ghidra_native.dll']` |
| native_sentinel_executed:db.NativeTableRecordCountTest | PASS | `{'tests': 7, 'failures': 0, 'errors': 0, 'skipped': 0}` |
| native_sentinel_executed:db.NativeDataTypeLeafRowCodecTest | PASS | `{'tests': 10, 'failures': 0, 'errors': 0, 'skipped': 0}` |
| native_sentinel_executed:db.NativeTableStorageTest | PASS | `{'tests': 23, 'failures': 0, 'errors': 0, 'skipped': 0}` |
| native_sentinel_executed:db.NativeFieldKeyRowWiringTest | PASS | `{'tests': 4, 'failures': 0, 'errors': 0, 'skipped': 0}` |
| c6_db | PASS | `[]` |
| c6_sm | PASS | `[]` |
| settings_switch_skeleton_test_present_10 | PASS | `{'tests': 10, 'failures': 0, 'errors': 0, 'skipped': 0}` |

## native 哨兵测试类（用于排除退化通过）

| 类 | tests | failures | errors | skipped |
|---|---:|---:|---:|---:|
| db.NativeTableRecordCountTest | 7 | 0 | 0 | 0 |
| db.NativeDataTypeLeafRowCodecTest | 10 | 0 | 0 | 0 |
| db.NativeTableStorageTest | 23 | 0 | 0 | 0 |
| db.NativeFieldKeyRowWiringTest | 4 | 0 | 0 | 0 |

## skip 名单（记名不折入 failures）

### :DB:test
- `db.NativeAddressMapTest#rangeCrossingSegmentBoundarySplits` — org.junit.AssumptionViolatedException: ghidra.db.nativeAddressMap.enabled is off
- `db.NativeAddressMapTest#memoryRelocatableAndAbsolute` — org.junit.AssumptionViolatedException: ghidra.db.nativeAddressMap.enabled is off
- `db.NativeAddressMapTest#singleSegmentKeyRange` — org.junit.AssumptionViolatedException: ghidra.db.nativeAddressMap.enabled is off
- `db.NativeAddressMapTest#registerAndStackGoldens` — org.junit.AssumptionViolatedException: ghidra.db.nativeAddressMap.enabled is off
- `db.NativeAddressMapTest#secondSegmentUsesItsBaseIndex` — org.junit.AssumptionViolatedException: ghidra.db.nativeAddressMap.enabled is off
- `db.NativeAddressMapTest#noAddressAndExtFrom` — org.junit.AssumptionViolatedException: ghidra.db.nativeAddressMap.enabled is off
- `db.NativeAddressMapTest#variableExternalAndHashGoldens` — org.junit.AssumptionViolatedException: ghidra.db.nativeAddressMap.enabled is off
- `db.NativeAddressMapTest#imageBaseShiftIsAppliedOnDecode` — org.junit.AssumptionViolatedException: ghidra.db.nativeAddressMap.enabled is off
- `db.NativeAddressMapTest#closedHandleIsRejected` — org.junit.AssumptionViolatedException: ghidra.db.nativeAddressMap.enabled is off
- `db.NativeAddressMapTest#missingBaseMatchesJavaInvalidKey` — org.junit.AssumptionViolatedException: ghidra.db.nativeAddressMap.enabled is off
- `db.NativeAddressMapTest#nonMemoryKeyRangeUsesTypeEncoding` — org.junit.AssumptionViolatedException: ghidra.db.nativeAddressMap.enabled is off
- `db.NativeCodeViewIsolationTest#aSecondBindingDoesNotTakeOverTheFirstView` — org.junit.AssumptionViolatedException: ghidra.db.nativeCode.enabled is off
- `db.NativeCodeViewTest#failedDowncallDoesNotCountAsCompleted` — org.junit.AssumptionViolatedException: ghidra.db.nativeCode.enabled is off
- `db.NativeCodeViewTest#oldHandlesFailLoudlyAfterResetNativeStorage` — org.junit.AssumptionViolatedException: ghidra.db.nativeCode.enabled is off
- `db.NativeCodeViewTest#missingKeyReportsFoundFalse` — org.junit.AssumptionViolatedException: ghidra.db.nativeCode.enabled is off
- `db.NativeCodeViewTest#cursorsWalkMultiRangesWithoutDuplicates` — org.junit.AssumptionViolatedException: ghidra.db.nativeCode.enabled is off
- `db.NativeCodeViewTest#pointReadCrossesTheBoundaryExactlyOnce` — org.junit.AssumptionViolatedException: ghidra.db.nativeCode.enabled is off
- `db.NativeCodeViewTest#variableCursorsBatchAndRetrySmallBuffers` — org.junit.AssumptionViolatedException: ghidra.db.nativeCode.enabled is off
- `db.NativeCodeViewTest#staleSnapshotIsReportedByBothFacades` — org.junit.AssumptionViolatedException: ghidra.db.nativeCode.enabled is off
- `db.NativeCodeViewTest#variableBlobsAndNulls` — org.junit.AssumptionViolatedException: ghidra.db.nativeCode.enabled is off
- `db.NativeCodeViewTest#pointAndBoundaryReads` — org.junit.AssumptionViolatedException: ghidra.db.nativeCode.enabled is off
- `db.NativeCodeViewTest#bindRejectsAJavaTable` — org.junit.AssumptionViolatedException: ghidra.db.nativeCode.enabled is off
- `db.NativeTablePersistenceTest#nativeTransactionsUndoRedoSaveAndSaveAsInvalidateCursors` — org.junit.AssumptionViolatedException: real-mode runner supplies driver/classpath
- `db.NativeTablePersistenceTest#productionFfmCursorContractUsesPersistentTree` — org.junit.AssumptionViolatedException: real-mode runner supplies driver/classpath
- `db.NativeTablePersistenceTest#javaAndNativeExchangePersistedFixedTables` — org.junit.AssumptionViolatedException: real-mode runner supplies driver/classpath
- `db.NativeTablePersistenceTest#javaAndNativeExchangePersistedVariableSparseTables` — org.junit.AssumptionViolatedException: real-mode runner supplies driver/classpath
- `db.NativeTablePersistenceTest#nativeReloadReopensStorageWithoutPins` — org.junit.AssumptionViolatedException: real-mode runner supplies driver/classpath
- `db.TableStorageRoutingTest#testResetNativeStoragesOnlyWhenHandleChanges` — org.junit.AssumptionViolatedException: requires a Java BufferMgr fixture
- `db.TableStorageRoutingTest#testUnsupportedSchemaFallsBack` — org.junit.AssumptionViolatedException: requires a Java BufferMgr fixture
- `db.TableStorageRoutingTest#testSaveAsKeepsStorageWhenNativeHandleIsUnchanged` — org.junit.AssumptionViolatedException: requires a Java BufferMgr fixture
### :SoftwareModeling:test
- `ghidra.app.plugin.assembler.sleigh.dsPIC30FAssemblyTest#testAssemble_clr_b_W4` — 
- `ghidra.app.plugin.assembler.sleigh.x86AssemblyTest#testAssemble_ADD_ECX_mEBX_n0x8m` — 
- `ghidra.program.database.data.SignatureClusterProductWiringDiffTest#productWiringLegsAndNoJvmReadAgree` — org.junit.AssumptionViolatedException: dbdump was not built, so the JVM-free read is not verified in this run
- `ghidra.util.charset.CharsetInfoManagerTest#generateCharsetInfoFile` — 

## 判据结果

RESULT: PASS

锚点重钉：DB `645/0/0/30`、SM `1236/0/0/4`。
