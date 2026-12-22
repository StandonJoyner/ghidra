/* ###
 * IP: GHIDRA
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 * 
 *      http://www.apache.org/licenses/LICENSE-2.0
 * 
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */
package ghidra.program.database.references;

import static org.junit.Assert.*;

import java.io.IOException;

import org.junit.*;

import db.*;
import db.util.ErrorHandler;
import generic.test.AbstractGenericTest;
import ghidra.program.database.ProgramDB;
import ghidra.program.database.map.AddressMap;
import ghidra.program.model.address.*;
import ghidra.program.model.lang.Language;
import ghidra.program.model.lang.LanguageID;
import ghidra.program.model.symbol.*;
import ghidra.program.util.DefaultLanguageService;

/**
 * LS-7 M2 wiring (design §4.4.2/§4.4.3/§4.4.9 item 2): the switch, the seven
 * counters and the refusal channel of {@link ReferenceNativeRowSwitch} are bound
 * to the W1–W9 write surfaces and to the {@code #0} index read.
 * <p>
 * The obligations under test:
 * <ol>
 * <li>switch off: not one of the seven counters moves, on any of the wired call
 * sites (from/to small lists, big-list append/clear, full scan);</li>
 * <li>switch on: a successful small-list write counts one {@code rowWrites} per
 * main row, a successful delete counts one {@code rowDeletes} per row removed and
 * never lands in {@code deleteRefused};</li>
 * <li>the {@code nativeDecodes}/{@code javaDecodes} split of the {@code #0} index
 * read follows {@code ghidra.db.nativeL2IndexRow}; a full scan moves
 * {@code rowReads} only;</li>
 * <li>both refusal tokens ({@code storage-io}, {@code null-sentinel-no-dyntable})
 * count exactly once in {@code writeRefused}; the NULL sentinel is refused only
 * while its paired dynamic table is absent, and a negative key is not mistaken for
 * an orphan (design §4.4.6/§4.4.7/§4.4.8);</li>
 * <li>{@code Ref Data} NULL is passed through as NULL, never as an empty blob;</li>
 * <li>enabling the switch changes no row encoding: the same content written with
 * the switch on and with it off produces the same row text.</li>
 * </ol>
 * The counters are process wide, so every assertion uses a delta. The row cases
 * need a {@code ProgramDB}, which is skipped when the native memory runtime is
 * unavailable (same shape as {@code FunctionNativeRowWiringTest}).
 */
public class ReferenceNativeRowWiringTest extends AbstractGenericTest {

	private static final String PROP = ReferenceNativeRowSwitch.ENABLED_PROP;
	private static final String INDEX_PROP = "ghidra.db.nativeL2IndexRow.enabled";

	private String savedProp;
	private String savedIndexProp;
	private ProgramDB program;
	private int transactionId = -1;
	private AddressFactory addressFactory;

	@Before
	public void setUp() {
		savedProp = System.getProperty(PROP);
		savedIndexProp = System.getProperty(INDEX_PROP);
		System.clearProperty(PROP);
		System.clearProperty(INDEX_PROP);
	}

	@After
	public void tearDown() {
		if (program != null) {
			if (transactionId >= 0) {
				program.endTransaction(transactionId, true);
				transactionId = -1;
			}
			program.release(this);
			program = null;
		}
		restore(PROP, savedProp);
		restore(INDEX_PROP, savedIndexProp);
	}

	private static void restore(String prop, String value) {
		if (value == null) {
			System.clearProperty(prop);
		}
		else {
			System.setProperty(prop, value);
		}
	}

	private long[] counters() {
		return new long[] { ReferenceNativeRowSwitch.rowWrites(),
			ReferenceNativeRowSwitch.rowDeletes(), ReferenceNativeRowSwitch.rowReads(),
			ReferenceNativeRowSwitch.nativeDecodes(), ReferenceNativeRowSwitch.javaDecodes(),
			ReferenceNativeRowSwitch.writeRefused(),
			ReferenceNativeRowSwitch.deleteRefused() };
	}

	@Test
	public void testSwitchDefaultsOffAndLeavesEveryCounterUntouched() {
		assertFalse("an absent property must default the gate off",
			ReferenceNativeRowSwitch.isEnabled());
		System.setProperty(PROP, "false");
		assertFalse("an explicit false must keep the gate off",
			ReferenceNativeRowSwitch.isEnabled());

		long[] before = counters();
		String textBefore = ReferenceNativeRowSwitch.countersText();

		ReferenceNativeRowSwitch.recordRowWrite();
		ReferenceNativeRowSwitch.recordRowDelete();
		ReferenceNativeRowSwitch.recordRowRead();
		ReferenceNativeRowSwitch.recordIndexDecode(true);
		ReferenceNativeRowSwitch.recordIndexDecode(false);
		ReferenceNativeRowSwitch.recordWriteRefused(
			ReferenceNativeRowSwitch.REFUSE_NULL_SENTINEL_NO_DYNTABLE);
		ReferenceNativeRowSwitch.recordDeleteRefused(ReferenceNativeRowSwitch.REFUSE_STORAGE_IO);

		assertArrayEquals("the switch off must leave all seven counters inert", before,
			counters());
		assertEquals("the switch off must not change the counter text", textBefore,
			ReferenceNativeRowSwitch.countersText());
	}

	@Test
	public void testSwitchOnCountsEveryCell() {
		System.setProperty(PROP, "true");
		assertTrue(ReferenceNativeRowSwitch.isEnabled());

		long writes = ReferenceNativeRowSwitch.rowWrites();
		ReferenceNativeRowSwitch.recordRowWrite();
		assertEquals(writes + 1, ReferenceNativeRowSwitch.rowWrites());

		long deletes = ReferenceNativeRowSwitch.rowDeletes();
		ReferenceNativeRowSwitch.recordRowDelete();
		assertEquals(deletes + 1, ReferenceNativeRowSwitch.rowDeletes());

		long reads = ReferenceNativeRowSwitch.rowReads();
		ReferenceNativeRowSwitch.recordRowRead();
		assertEquals(reads + 1, ReferenceNativeRowSwitch.rowReads());

		long nativeDecodes = ReferenceNativeRowSwitch.nativeDecodes();
		long javaDecodes = ReferenceNativeRowSwitch.javaDecodes();
		ReferenceNativeRowSwitch.recordIndexDecode(true);
		assertEquals("the kernel index stream is the native bucket", nativeDecodes + 1,
			ReferenceNativeRowSwitch.nativeDecodes());
		assertEquals(javaDecodes, ReferenceNativeRowSwitch.javaDecodes());

		ReferenceNativeRowSwitch.recordIndexDecode(false);
		assertEquals("the Java B+ tree stream is the java bucket", javaDecodes + 1,
			ReferenceNativeRowSwitch.javaDecodes());
		assertEquals(nativeDecodes + 1, ReferenceNativeRowSwitch.nativeDecodes());

		long writeRefused = ReferenceNativeRowSwitch.writeRefused();
		long deleteRefused = ReferenceNativeRowSwitch.deleteRefused();
		ReferenceNativeRowSwitch.recordWriteRefused(
			ReferenceNativeRowSwitch.REFUSE_NULL_SENTINEL_NO_DYNTABLE);
		assertEquals(writeRefused + 1, ReferenceNativeRowSwitch.writeRefused());
		assertEquals("a write refusal is not a delete refusal", deleteRefused,
			ReferenceNativeRowSwitch.deleteRefused());

		ReferenceNativeRowSwitch.recordWriteRefused(ReferenceNativeRowSwitch.REFUSE_STORAGE_IO);
		assertEquals("both write-refusal causes share the one counter", writeRefused + 2,
			ReferenceNativeRowSwitch.writeRefused());

		ReferenceNativeRowSwitch.recordDeleteRefused(ReferenceNativeRowSwitch.REFUSE_STORAGE_IO);
		assertEquals(deleteRefused + 1, ReferenceNativeRowSwitch.deleteRefused());
		assertEquals(writeRefused + 2, ReferenceNativeRowSwitch.writeRefused());

		System.out.println("WIRING-COUNTS adapter " + ReferenceNativeRowSwitch.countersText());
	}

	@Test
	public void testSuccessfulDeleteMovesRowDeletesOnly() {
		System.setProperty(PROP, "true");
		long[] before = counters();

		ReferenceNativeRowSwitch.recordRowDelete();

		assertEquals("a successful delete counts in rowDeletes", before[1] + 1,
			ReferenceNativeRowSwitch.rowDeletes());
		assertEquals("a successful delete is not a refusal", before[6],
			ReferenceNativeRowSwitch.deleteRefused());
		assertEquals(before[0], ReferenceNativeRowSwitch.rowWrites());
		assertEquals(before[5], ReferenceNativeRowSwitch.writeRefused());
	}

	@Test
	public void testSwitchOffLeavesTheWiredCallSitesInert() throws Exception {
		ensureProgram();

		long[] before = counters();
		ReferenceManager referenceManager = program.getReferenceManager();
		Address from = addr(0x1000);
		Address to = addr(0x2000);

		Reference ref = referenceManager.addMemoryReference(from, to, RefType.READ,
			SourceType.USER_DEFINED, 0);
		assertNotNull("the write still lands with the switch off", ref);
		assertTrue("the row is readable with the switch off",
			referenceManager.getReferencesFrom(from).length > 0);

		BigRefListV0 big = newBigList(0x3000);
		big.addRef(addr(0x3000), addr(0x4000), RefType.READ, 0, -1, true,
			SourceType.USER_DEFINED, false, false, 0);
		assertTrue("the big-list row delete still works with the switch off",
			big.removeRef(addr(0x4000), 0));

		referenceManager.delete(ref);

		assertArrayEquals("the switch off must leave all seven counters inert", before,
			counters());
	}

	@Test
	public void testSwitchOnCountsSmallListWritesAndDeletes() throws Exception {
		ensureProgram();
		System.setProperty(PROP, "true");

		long[] before = counters();
		long writes = before[0];
		long deletes = before[1];

		ReferenceManager referenceManager = program.getReferenceManager();
		Address from = addr(0x1000);
		Address to = addr(0x2000);
		Reference ref = referenceManager.addMemoryReference(from, to, RefType.READ,
			SourceType.USER_DEFINED, 0);
		assertNotNull(ref);

		assertEquals("one FROM REFS row plus one TO REFS row", writes + 2,
			ReferenceNativeRowSwitch.rowWrites());
		assertEquals("a write is not a delete", deletes, ReferenceNativeRowSwitch.rowDeletes());

		writes = ReferenceNativeRowSwitch.rowWrites();
		referenceManager.delete(ref);
		assertEquals("the delete writes no row", writes, ReferenceNativeRowSwitch.rowWrites());
		assertEquals("one FROM REFS row plus one TO REFS row removed", deletes + 2,
			ReferenceNativeRowSwitch.rowDeletes());
		assertEquals("a small-list delete is never refused", before[6],
			ReferenceNativeRowSwitch.deleteRefused());

		System.out.println("WIRING-COUNTS adapter " + ReferenceNativeRowSwitch.countersText());
	}

	@Test
	public void testW8UpdateRecordCountsOneRowWriteThroughTheAdapter() throws Exception {
		ensureProgram();
		System.setProperty(PROP, "true");

		Address from = addr(0x6000);
		Address to = addr(0x7000);
		RefListV0 list = RefListV0.createNew(from, newFromAdapter(), program.getAddressMap(),
			program, true);

		long[] before = counters();
		list.addRef(from, to, RefType.READ, 0, -1, true, SourceType.USER_DEFINED, false, false, 0);

		assertEquals("W8 is one main-row write, counted once at the adapter (W1)", before[0] + 1,
			ReferenceNativeRowSwitch.rowWrites());
		assertEquals(before[1], ReferenceNativeRowSwitch.rowDeletes());
		assertEquals("a small-list write is not a read", before[2],
			ReferenceNativeRowSwitch.rowReads());
	}

	@Test
	public void testW9RemoveAllCountsOneRowDeleteThroughTheAdapter() throws Exception {
		ensureProgram();
		System.setProperty(PROP, "true");

		Address from = addr(0x6000);
		Address to = addr(0x7000);
		RefListV0 list = RefListV0.createNew(from, newFromAdapter(), program.getAddressMap(),
			program, true);
		list.addRef(from, to, RefType.READ, 0, -1, true, SourceType.USER_DEFINED, false, false, 0);
		long key = program.getAddressMap().getKey(from, false);
		assertNotNull("the W8 write must have landed before W9 runs",
			program.getDBHandle().getTable(FromAdapter.FROM_REFS_TABLE_NAME).getRecord(key));

		long[] before = counters();
		list.removeAll();

		assertEquals("W9 is one main-row delete, counted once at the adapter (W2)",
			before[1] + 1, ReferenceNativeRowSwitch.rowDeletes());
		assertEquals("a clear writes no row", before[0],
			ReferenceNativeRowSwitch.rowWrites());
		assertEquals("a clear is never refused", before[6],
			ReferenceNativeRowSwitch.deleteRefused());
		assertNull("the main row must be gone",
			program.getDBHandle().getTable(FromAdapter.FROM_REFS_TABLE_NAME).getRecord(key));
	}

	@Test
	public void testRemoveAllReferencesFromReachesW9AndCountsEachRowOnce() throws Exception {
		ensureProgram();
		System.setProperty(PROP, "true");

		ReferenceManager referenceManager = program.getReferenceManager();
		Address from = addr(0x9000);
		Address to = addr(0x9100);
		assertNotNull(referenceManager.addMemoryReference(from, to, RefType.READ,
			SourceType.USER_DEFINED, 0));

		long deletes = ReferenceNativeRowSwitch.rowDeletes();
		long writes = ReferenceNativeRowSwitch.rowWrites();
		referenceManager.removeAllReferencesFrom(from);

		// One TO REFS row for the single reference (W4) plus the FROM REFS main row
		// cleared by RefListV0.removeAll (W9 -> W2); each row is counted once.
		assertEquals("W9 is reachable from the public API and counts each row once",
			deletes + 2, ReferenceNativeRowSwitch.rowDeletes());
		assertEquals("the clear writes no row", writes,
			ReferenceNativeRowSwitch.rowWrites());
		assertEquals(0, referenceManager.getReferencesFrom(from).length);
	}

	@Test
	public void testBigListAppendCountsRowWritesAndClearCountsRowDeletes() throws Exception {
		ensureProgram();
		System.setProperty(PROP, "true");

		Address from = addr(0x3000);
		Address first = addr(0x4000);
		Address second = addr(0x5000);

		long[] before = counters();
		long writes = before[0];
		BigRefListV0 big = newBigList(0x3000);
		big.addRef(from, first, RefType.READ, 0, -1, true, SourceType.USER_DEFINED, false, false,
			0);
		assertEquals("W5 append plus the main-row count update", writes + 2,
			ReferenceNativeRowSwitch.rowWrites());

		writes = ReferenceNativeRowSwitch.rowWrites();
		big.addRef(from, second, RefType.READ, 0, -1, true, SourceType.USER_DEFINED, false, false,
			0);
		assertEquals(writes + 2, ReferenceNativeRowSwitch.rowWrites());

		long deletes = ReferenceNativeRowSwitch.rowDeletes();
		assertTrue(big.removeRef(first, 0));
		assertEquals("W6 one dynamic row, plus the main-row rewrite is a write only", deletes + 1,
			ReferenceNativeRowSwitch.rowDeletes());

		deletes = ReferenceNativeRowSwitch.rowDeletes();
		assertTrue("the last dynamic row delete also clears the list", big.removeRef(second, 0));
		assertEquals("W6 row, W7 clear of an already empty table does not double count, "
				+ "and the main row (W2) is counted once",
			deletes + 2, ReferenceNativeRowSwitch.rowDeletes());
		assertEquals("no delete may be refused here", before[6],
			ReferenceNativeRowSwitch.deleteRefused());
	}

	@Test
	public void testIndexDecodeSplitFollowsTheIndexStreamSwitch() throws Exception {
		ensureProgram();
		System.setProperty(PROP, "true");

		Address from = addr(0x3000);
		Address to = addr(0x4000);
		BigRefListV0 big = newBigList(0x3000);
		big.addRef(from, to, RefType.READ, 0, -1, true, SourceType.USER_DEFINED, false, false, 0);

		System.setProperty(INDEX_PROP, "true");
		long reads = ReferenceNativeRowSwitch.rowReads();
		long nativeDecodes = ReferenceNativeRowSwitch.nativeDecodes();
		long javaDecodes = ReferenceNativeRowSwitch.javaDecodes();
		assertNotNull("the #0 index read must find the row", big.getRef(to, 0));
		assertEquals("getRef(Address,int) is one read entry point", reads + 1,
			ReferenceNativeRowSwitch.rowReads());
		assertEquals("nativeL2IndexRow on asks the kernel index stream", nativeDecodes + 1,
			ReferenceNativeRowSwitch.nativeDecodes());
		assertEquals(javaDecodes, ReferenceNativeRowSwitch.javaDecodes());

		System.setProperty(INDEX_PROP, "false");
		nativeDecodes = ReferenceNativeRowSwitch.nativeDecodes();
		javaDecodes = ReferenceNativeRowSwitch.javaDecodes();
		assertNotNull(big.getRef(to, 0));
		assertEquals("nativeL2IndexRow off asks the Java B+ tree", javaDecodes + 1,
			ReferenceNativeRowSwitch.javaDecodes());
		assertEquals(nativeDecodes, ReferenceNativeRowSwitch.nativeDecodes());

		nativeDecodes = ReferenceNativeRowSwitch.nativeDecodes();
		javaDecodes = ReferenceNativeRowSwitch.javaDecodes();
		reads = ReferenceNativeRowSwitch.rowReads();
		assertTrue("the full scan sees the row", big.getRefs().hasNext());
		assertEquals("a full scan is one read entry point", reads + 1,
			ReferenceNativeRowSwitch.rowReads());
		assertEquals("a full scan is never guessed into a decode bucket",
			nativeDecodes + javaDecodes,
			ReferenceNativeRowSwitch.nativeDecodes() + ReferenceNativeRowSwitch.javaDecodes());
	}

	@Test
	public void testBothRefusalTokensCountOnceInWriteRefused() {
		System.setProperty(PROP, "true");

		long refused = ReferenceNativeRowSwitch.writeRefused();
		ReferenceNativeRowSwitch.recordWriteRefused(ReferenceNativeRowSwitch.REFUSE_STORAGE_IO);
		assertEquals(refused + 1, ReferenceNativeRowSwitch.writeRefused());

		ReferenceNativeRowSwitch.recordWriteRefused(
			ReferenceNativeRowSwitch.REFUSE_NULL_SENTINEL_NO_DYNTABLE);
		assertEquals("the two tokens share the one counter, one count each", refused + 2,
			ReferenceNativeRowSwitch.writeRefused());

		long deleteRefused = ReferenceNativeRowSwitch.deleteRefused();
		ReferenceNativeRowSwitch.recordDeleteRefused(ReferenceNativeRowSwitch.REFUSE_STORAGE_IO);
		assertEquals("the delete refusal is single-listed", deleteRefused + 1,
			ReferenceNativeRowSwitch.deleteRefused());
		assertEquals(refused + 2, ReferenceNativeRowSwitch.writeRefused());
	}

	@Test
	public void testNullSentinelWithoutDynamicTableIsRefused() throws Exception {
		ensureProgram();
		System.setProperty(PROP, "true");

		FromAdapterV0 adapter = newFromAdapter();
		long key = 0x7f00L;
		assertNull("the fixture needs a key without a dynamic table",
			program.getDBHandle().getTable(BigRefListV0.tableName(key, true)));

		DBRecord rec = FromAdapter.FROM_REFS_SCHEMA.createRecord(key);
		rec.setIntValue(FromAdapter.REF_COUNT_COL, 0);
		rec.setBinaryData(FromAdapter.REF_DATA_COL, null);

		long writes = ReferenceNativeRowSwitch.rowWrites();
		long refused = ReferenceNativeRowSwitch.writeRefused();
		try {
			adapter.putRecord(rec);
			fail("a NULL main row without its dynamic table must be refused");
		}
		catch (IOException e) {
			assertTrue("the refusal must name the missing pairing: " + e.getMessage(),
				e.getMessage().contains(BigRefListV0.tableName(key, true)));
		}
		assertEquals("REFUSE reason=" + ReferenceNativeRowSwitch.REFUSE_NULL_SENTINEL_NO_DYNTABLE,
			refused + 1, ReferenceNativeRowSwitch.writeRefused());
		assertEquals("a refused write is not a row write", writes,
			ReferenceNativeRowSwitch.rowWrites());
		assertNull("a refused write must leave no row behind",
			program.getDBHandle().getTable(FromAdapter.FROM_REFS_TABLE_NAME).getRecord(key));

		long toKey = 0x7f01L;
		DBRecord toRec = ToAdapter.TO_REFS_SCHEMA.createRecord(toKey);
		toRec.setIntValue(ToAdapter.REF_COUNT_COL, 0);
		toRec.setBinaryData(ToAdapter.REF_DATA_COL, null);
		toRec.setByteValue(ToAdapter.REF_LEVEL_COL, (byte) -1);

		refused = ReferenceNativeRowSwitch.writeRefused();
		try {
			newToAdapter().putRecord(toRec);
			fail("the TO side must refuse the same missing pairing");
		}
		catch (IOException e) {
			assertTrue("the TO refusal must name the missing pairing: " + e.getMessage(),
				e.getMessage().contains(BigRefListV0.tableName(toKey, false)));
		}
		assertEquals("the TO side shares the same refusal token", refused + 1,
			ReferenceNativeRowSwitch.writeRefused());
		assertNull("the refused TO row must not land",
			program.getDBHandle().getTable(ToAdapter.TO_REFS_TABLE_NAME).getRecord(toKey));
	}

	@Test
	public void testNegativeKeyWithItsTableIsNotAnOrphan() throws Exception {
		ensureProgram();
		System.setProperty(PROP, "true");

		// 0xfffffffffffffffe is a legal address key, so the pairing check must compare
		// the exact 16-character bit pattern and never apply a key >= 0 predicate.
		long key = -2L;
		String dynamicTable = BigRefListV0.tableName(key, true);
		assertEquals("FromBigRefList_fffffffffffffffe", dynamicTable);
		program.getDBHandle()
				.createTable(dynamicTable, BigRefListV0.BIG_REFS_SCHEMA,
					new int[] { BigRefListV0.ADDRESS_COL });

		DBRecord rec = FromAdapter.FROM_REFS_SCHEMA.createRecord(key);
		rec.setIntValue(FromAdapter.REF_COUNT_COL, 0);
		rec.setBinaryData(FromAdapter.REF_DATA_COL, null);

		long writes = ReferenceNativeRowSwitch.rowWrites();
		long refused = ReferenceNativeRowSwitch.writeRefused();
		newFromAdapter().putRecord(rec);

		assertEquals("a negative key is not an orphan when its table exists", refused,
			ReferenceNativeRowSwitch.writeRefused());
		assertEquals(writes + 1, ReferenceNativeRowSwitch.rowWrites());
		assertNotNull("the main row must land",
			program.getDBHandle().getTable(FromAdapter.FROM_REFS_TABLE_NAME).getRecord(key));
	}

	@Test
	public void testNullRefDataIsPassedThroughNotTreatedAsEmpty() throws Exception {
		ensureProgram();
		System.setProperty(PROP, "true");

		Address from = addr(0x3000);
		Address to = addr(0x4000);
		BigRefListV0 big = newBigList(0x3000);
		big.addRef(from, to, RefType.READ, 0, -1, true, SourceType.USER_DEFINED, false, false, 0);

		long key = program.getAddressMap().getKey(from, false);
		Table table = program.getDBHandle().getTable(FromAdapter.FROM_REFS_TABLE_NAME);
		DBRecord main = table.getRecord(key);
		assertNotNull("the big-list main row must exist", main);
		assertNull("Ref Data must stay NULL, never an empty blob",
			main.getBinaryData(FromAdapter.REF_DATA_COL));
		assertEquals("the main row counts the dynamic rows", 1,
			main.getIntValue(FromAdapter.REF_COUNT_COL));
		assertNotNull("the paired dynamic table must exist",
			program.getDBHandle().getTable(BigRefListV0.tableName(key, true)));
	}

	@Test
	public void testEnablingTheSwitchChangesNoRowData() throws Exception {
		ensureProgram();

		ReferenceManager referenceManager = program.getReferenceManager();
		Address from = addr(0x1000);
		Address to = addr(0x2000);
		assertNotNull(referenceManager.addMemoryReference(from, to, RefType.FLOW,
			SourceType.USER_DEFINED, 0));
		String before = fromRowText(from);

		System.setProperty(PROP, "true");
		assertEquals("the switch must not alter stored rows", before, fromRowText(from));

		Address on = addr(0x1004);
		assertNotNull(referenceManager.addMemoryReference(on, to, RefType.FLOW,
			SourceType.USER_DEFINED, 0));
		assertEquals("a row written with the switch on is still one row", before,
			fromRowText(from));
		String writtenOn = fromRowText(on);

		System.setProperty(PROP, "false");
		assertEquals(1, referenceManager.getReferencesFrom(from).length);
		assertEquals("turning the switch off again leaves rows unchanged", before,
			fromRowText(from));

		referenceManager.delete(referenceManager.getReferencesFrom(on)[0]);
		assertNotNull(referenceManager.addMemoryReference(on, to, RefType.FLOW,
			SourceType.USER_DEFINED, 0));
		assertEquals("the same content written with the switch off has the same row text",
			writtenOn, fromRowText(on));

		System.out.println("WIRING-COUNTS manager " + ReferenceDBManager.nativeRowWiringCounts());
	}

	private FromAdapterV0 newFromAdapter() throws Exception {
		ErrorHandler errHandler = program.getReferenceManager();
		return new FromAdapterV0(program.getDBHandle(), false, program.getAddressMap(),
			errHandler);
	}

	private ToAdapterV1 newToAdapter() throws Exception {
		ErrorHandler errHandler = program.getReferenceManager();
		return new ToAdapterV1(program.getDBHandle(), false, program.getAddressMap(), errHandler);
	}

	private BigRefListV0 newBigList(long offset) throws Exception {
		Address from = addr(offset);
		return BigRefListV0.createNew(from, newFromAdapter(), program.getAddressMap(), program,
			true);
	}

	private Address addr(long offset) {
		return addressFactory.getDefaultAddressSpace().getAddress(offset);
	}

	private void ensureProgram() throws Exception {
		DBHandle probe = new DBHandle();
		boolean nativeReady = probe.getNativeBufferMgrHandle() != 0;
		probe.close();
		Assume.assumeTrue("native buffer manager unavailable (switch, DLL or build-id missing)",
			nativeReady);

		Language language = DefaultLanguageService.getLanguageService()
				.getLanguage(new LanguageID("Toy:BE:64:default"));
		try {
			program = new ProgramDB("ls7-m2-wiring", language,
				language.getDefaultCompilerSpec(), this);
		}
		catch (UnsupportedOperationException e) {
			Assume.assumeTrue("native memory runtime unavailable: " + e.getMessage(), false);
			return;
		}
		addressFactory = program.getAddressFactory();
		transactionId = program.startTransaction("ls7-m2-wiring");
	}

	private String fromRowText(Address from) throws Exception {
		AddressMap addrMap = program.getAddressMap();
		long key = addrMap.getKey(from, false);
		Table table = program.getDBHandle().getTable(FromAdapter.FROM_REFS_TABLE_NAME);
		assertNotNull("the FROM REFS table must exist", table);
		DBRecord rec = table.getRecord(key);
		assertNotNull("the FROM REFS row for " + from + " must exist", rec);
		byte[] data = rec.getBinaryData(FromAdapter.REF_DATA_COL);
		return "key=" + key + " count=" + rec.getIntValue(FromAdapter.REF_COUNT_COL) + " data=" +
			(data == null ? "null" : hex(data));
	}

	private static String hex(byte[] data) {
		StringBuilder sb = new StringBuilder(data.length * 2);
		for (byte b : data) {
			sb.append(String.format("%02x", b));
		}
		return sb.toString();
	}
}
