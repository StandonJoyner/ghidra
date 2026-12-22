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

import org.junit.*;

import db.DBHandle;
import db.DBRecord;
import db.Table;
import generic.test.AbstractGenericTest;
import ghidra.program.database.ProgramDB;
import ghidra.program.database.map.AddressMap;
import ghidra.program.model.address.Address;
import ghidra.program.model.address.AddressFactory;
import ghidra.program.model.lang.Language;
import ghidra.program.model.lang.LanguageID;
import ghidra.program.model.symbol.RefType;
import ghidra.program.model.symbol.ReferenceManager;
import ghidra.program.model.symbol.SourceType;
import ghidra.program.util.DefaultLanguageService;

/**
 * LS-7 M2 skeleton (design §4.4.9 item 1): {@link ReferenceNativeRowSwitch} ships
 * the switch, the seven counters and the refusal channel with <b>no product call
 * site</b>. The obligations are therefore tested on the switch itself:
 * <ol>
 * <li>default off: not one counter moves, and the text form does not change;</li>
 * <li>switch on: every one of the seven counters moves exactly once per entry
 * point, and the {@code nativeDecodes}/{@code javaDecodes} split follows the stream
 * argument;</li>
 * <li>a successful delete counts in {@code rowDeletes} only, never in
 * {@code deleteRefused};</li>
 * <li>enabling the switch changes no row data, and no product call site moves a
 * counter even while it is on.</li>
 * </ol>
 * The counters are process wide, so every assertion uses a delta. The switch and
 * counter cases need no native runtime; only the row case needs a {@code ProgramDB},
 * which is skipped when the native memory runtime is unavailable (same shape as
 * {@code FunctionNativeRowWiringTest}).
 */
public class ReferenceNativeRowWiringTest extends AbstractGenericTest {

	private static final String PROP = ReferenceNativeRowSwitch.ENABLED_PROP;

	private String savedProp;
	private ProgramDB program;
	private int transactionId = -1;
	private AddressFactory addressFactory;

	@Before
	public void setUp() {
		savedProp = System.getProperty(PROP);
		System.clearProperty(PROP);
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
		if (savedProp == null) {
			System.clearProperty(PROP);
		}
		else {
			System.setProperty(PROP, savedProp);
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
	public void testEnablingTheSwitchChangesNoRowData() throws Exception {
		ensureProgram();

		ReferenceManager referenceManager = program.getReferenceManager();
		Address from = addr(0x1000);
		Address to = addr(0x2000);
		assertNotNull(referenceManager.addMemoryReference(from, to, RefType.FLOW,
			SourceType.USER_DEFINED, 0));
		String before = fromRowText(from);

		System.setProperty(PROP, "true");
		long[] countersBefore = counters();
		assertEquals("the switch must not alter stored rows", before, fromRowText(from));

		assertNotNull(referenceManager.addMemoryReference(addr(0x1004), to, RefType.FLOW,
			SourceType.USER_DEFINED, 0));
		assertEquals("a row written with the switch on is still one row", before,
			fromRowText(from));
		assertArrayEquals("no product call site may move the counters", countersBefore,
			counters());

		System.setProperty(PROP, "false");
		assertEquals(1, referenceManager.getReferencesFrom(from).length);
		assertEquals("turning the switch off again leaves rows unchanged", before,
			fromRowText(from));

		System.out.println("WIRING-COUNTS manager " + ReferenceDBManager.nativeRowWiringCounts());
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
