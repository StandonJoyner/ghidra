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
package ghidra.program.database.data;

import static org.junit.Assert.*;

import java.io.IOException;
import java.util.*;

import org.junit.*;

import db.*;
import generic.test.AbstractGenericTest;

/**
 * LS-5d M2: {@link SettingsNativeRowSwitch} is wired into
 * {@link SettingsDBAdapterV1} for counting only.
 * <p>
 * Obligations, all on the adapter's own table call sites:
 * <ol>
 * <li>switch off: not one counter moves (the binding point is inert);</li>
 * <li>switch on: R1 {@code findRecords}, R2 {@code getRecord}, R3
 * {@code iterator} and R4 {@code indexIterator} each count one {@code rowReads}
 * at the adapter's table touch;</li>
 * <li>R1/R4 additionally feed the {@code nativeDecodes}/{@code javaDecodes} split,
 * which follows {@code ghidra.db.nativeL2IndexRow};</li>
 * <li>{@code addAllValues} moves {@code fullScans} only, and the delete paths plus
 * {@code initNameMaps} move no counter ({@code nonMigrated.*});</li>
 * <li>enabling the switch changes no data: the same rows read back identically in
 * both states (design §5.4 rollback clause).</li>
 * </ol>
 * The counters are process wide, so every assertion uses a delta. The test needs
 * the native memory runtime (C7 removed the Java memory planes); without it the
 * class is skipped, exactly like the other native-only database tests.
 */
public class SettingsNativeRowWiringTest extends AbstractGenericTest {

	private static final String PROP = "ghidra.db.nativeSettingsRowCodec.enabled";
	private static final String INDEX_PROP = "ghidra.db.nativeL2IndexRow.enabled";

	private String savedProp;
	private String savedIndexProp;
	private DBHandle handle;
	private long transactionId = -1;
	private SettingsDBAdapterV1 adapter;

	@Before
	public void setUp() throws Exception {
		savedProp = System.getProperty(PROP);
		savedIndexProp = System.getProperty(INDEX_PROP);
		System.clearProperty(PROP);
		System.clearProperty(INDEX_PROP);

		handle = new DBHandle();
		Assume.assumeTrue("native buffer manager unavailable (switch, DLL or build-id missing)",
			handle.getNativeBufferMgrHandle() != 0);
		transactionId = handle.startTransaction();
		adapter = new SettingsDBAdapterV1("Default Settings", handle, true);
	}

	@After
	public void tearDown() throws Exception {
		if (handle != null) {
			if (transactionId >= 0) {
				handle.endTransaction(transactionId, true);
				transactionId = -1;
			}
			handle.close();
			handle = null;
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

	/**
	 * Three rows, two associations, two names. Seeded with the switch off so the
	 * fixture itself never moves a counter.
	 */
	private void seed() throws IOException {
		adapter.createSettingsRecord(10, "alpha", "a", 1);
		adapter.createSettingsRecord(10, "beta", "b", 2);
		adapter.createSettingsRecord(20, "alpha", null, 3);
	}

	private static String rowText(DBRecord rec) {
		return rec.getKey() + "|" + rec.getLongValue(SettingsDBAdapter.SETTINGS_ASSOCIATION_ID_COL) +
			"|" + rec.getShortValue(SettingsDBAdapter.SETTINGS_NAME_INDEX_COL) + "|" +
			rec.getLongValue(SettingsDBAdapter.SETTINGS_LONG_VALUE_COL) + "|" +
			rec.getString(SettingsDBAdapter.SETTINGS_STRING_VALUE_COL);
	}

	private static Map<Long, String> rowsByKey(RecordIterator it) throws IOException {
		Map<Long, String> rows = new TreeMap<>();
		while (it.hasNext()) {
			DBRecord rec = it.next();
			rows.put(rec.getKey(), rowText(rec));
		}
		return rows;
	}

	@Test
	public void testSwitchOffLeavesEveryCounterInert() throws Exception {
		seed();
		long reads = SettingsNativeRowSwitch.rowReads();
		long nativeDecodes = SettingsNativeRowSwitch.nativeDecodes();
		long javaDecodes = SettingsNativeRowSwitch.javaDecodes();
		long fullScans = SettingsNativeRowSwitch.fullScans();
		String textBefore = SettingsNativeRowSwitch.countersText();

		adapter.getSettingsKeys(10);
		adapter.getSettingsNames(10);
		adapter.getSettingsRecord(10, "alpha");
		adapter.getSettingsRecord(0L);
		assertTrue(adapter.getRecords().hasNext());
		assertTrue(adapter.getRecords(10, 20).hasNext());
		Set<String> values = new TreeSet<>();
		adapter.addAllValues("alpha", values);

		adapter.invalidateNameCache();
		adapter.getSettingName(adapter.getSettingsRecordForDeletion(0L));
		adapter.removeSettingsRecord(10, "beta");
		adapter.removeAllSettingsRecords(20);

		assertEquals("switch off must not count reads", reads,
			SettingsNativeRowSwitch.rowReads());
		assertEquals("switch off must not count native decodes", nativeDecodes,
			SettingsNativeRowSwitch.nativeDecodes());
		assertEquals("switch off must not count java decodes", javaDecodes,
			SettingsNativeRowSwitch.javaDecodes());
		assertEquals("switch off must not count full scans", fullScans,
			SettingsNativeRowSwitch.fullScans());
		assertEquals("switch off must not change the counter text", textBefore,
			SettingsNativeRowSwitch.countersText());
	}

	@Test
	public void testSwitchOnCountsR1AndTheIndexDecode() throws Exception {
		seed();
		System.setProperty(PROP, "true");
		System.setProperty(INDEX_PROP, "true");
		long reads = SettingsNativeRowSwitch.rowReads();
		long nativeDecodes = SettingsNativeRowSwitch.nativeDecodes();
		long javaDecodes = SettingsNativeRowSwitch.javaDecodes();

		assertEquals(2, adapter.getSettingsKeys(10).length);

		assertEquals("R1 counts one rowReads", reads + 1, SettingsNativeRowSwitch.rowReads());
		assertEquals("R1 is an index read: kernel stream on", nativeDecodes + 1,
			SettingsNativeRowSwitch.nativeDecodes());
		assertEquals(javaDecodes, SettingsNativeRowSwitch.javaDecodes());
	}

	@Test
	public void testSwitchOnCountsR2AtTheTableTouch() throws Exception {
		seed();
		System.setProperty(PROP, "true");
		long reads = SettingsNativeRowSwitch.rowReads();

		DBRecord rec = adapter.getSettingsRecord(0L);

		assertNotNull("the row is still readable with the switch on", rec);
		assertEquals("R2 counts one rowReads per table touch", reads + 1,
			SettingsNativeRowSwitch.rowReads());
	}

	@Test
	public void testSwitchOnCountsR3AndR4() throws Exception {
		seed();
		System.setProperty(PROP, "true");
		System.setProperty(INDEX_PROP, "true");

		long reads = SettingsNativeRowSwitch.rowReads();
		assertTrue(adapter.getRecords().hasNext());
		assertEquals("R3 counts one rowReads", reads + 1, SettingsNativeRowSwitch.rowReads());

		reads = SettingsNativeRowSwitch.rowReads();
		long nativeDecodes = SettingsNativeRowSwitch.nativeDecodes();
		assertTrue(adapter.getRecords(10, 20).hasNext());
		assertEquals("R4 counts one rowReads", reads + 1, SettingsNativeRowSwitch.rowReads());
		assertEquals("R4 is an index read: kernel stream on", nativeDecodes + 1,
			SettingsNativeRowSwitch.nativeDecodes());
	}

	@Test
	public void testReadEntriesCountEveryRowTouch() throws Exception {
		seed();
		System.setProperty(PROP, "true");
		System.setProperty(INDEX_PROP, "true");
		long reads = SettingsNativeRowSwitch.rowReads();

		// getSettingsNames: one R1 plus one R2 per row of the association.
		String[] names = adapter.getSettingsNames(10);
		assertArrayEquals(new String[] { "alpha", "beta" }, names);
		assertEquals("R1 + 2 x R2", reads + 3, SettingsNativeRowSwitch.rowReads());

		// getSettingsRecord(assoc,name): one R1 plus one R2 per row tried.
		reads = SettingsNativeRowSwitch.rowReads();
		DBRecord rec = adapter.getSettingsRecord(20, "alpha");
		assertNotNull(rec);
		assertEquals("R1 + one R2 (single row association)", reads + 2,
			SettingsNativeRowSwitch.rowReads());
	}

	@Test
	public void testFullScanIsCountedSeparatelyFromRowReads() throws Exception {
		seed();
		System.setProperty(PROP, "true");
		long reads = SettingsNativeRowSwitch.rowReads();
		long fullScans = SettingsNativeRowSwitch.fullScans();

		Set<String> values = new TreeSet<>();
		adapter.addAllValues("alpha", values);

		assertTrue("the scan still returns values", values.contains("a"));
		assertEquals("addAllValues must not move rowReads", reads,
			SettingsNativeRowSwitch.rowReads());
		assertEquals("addAllValues counts one fullScans", fullScans + 1,
			SettingsNativeRowSwitch.fullScans());
	}

	@Test
	public void testDeletePathsAndNameMapsAreNotCounted() throws Exception {
		seed();
		System.setProperty(PROP, "true");
		long reads = SettingsNativeRowSwitch.rowReads();
		long fullScans = SettingsNativeRowSwitch.fullScans();

		adapter.invalidateNameCache();
		DBRecord rec = adapter.getSettingsRecordForDeletion(0L);
		assertNotNull(rec);
		assertNotNull("initNameMaps still resolves the name", adapter.getSettingName(rec));
		assertTrue(adapter.removeSettingsRecord(10, "beta"));
		adapter.removeAllSettingsRecords(20);

		assertEquals("delete paths and initNameMaps must not move rowReads", reads,
			SettingsNativeRowSwitch.rowReads());
		assertEquals("delete paths must not move fullScans", fullScans,
			SettingsNativeRowSwitch.fullScans());
	}

	@Test
	public void testDecodeSplitFollowsTheIndexStreamSwitch() throws Exception {
		seed();
		System.setProperty(PROP, "true");

		System.setProperty(INDEX_PROP, "true");
		long nativeDecodes = SettingsNativeRowSwitch.nativeDecodes();
		long javaDecodes = SettingsNativeRowSwitch.javaDecodes();
		adapter.getSettingsKeys(10);
		assertEquals("nativeL2IndexRow on asks the kernel index stream", nativeDecodes + 1,
			SettingsNativeRowSwitch.nativeDecodes());
		assertEquals(javaDecodes, SettingsNativeRowSwitch.javaDecodes());

		System.setProperty(INDEX_PROP, "false");
		nativeDecodes = SettingsNativeRowSwitch.nativeDecodes();
		javaDecodes = SettingsNativeRowSwitch.javaDecodes();
		adapter.getSettingsKeys(10);
		assertEquals("nativeL2IndexRow off asks the Java B+ tree", javaDecodes + 1,
			SettingsNativeRowSwitch.javaDecodes());
		assertEquals(nativeDecodes, SettingsNativeRowSwitch.nativeDecodes());
	}

	@Test
	public void testEnablingTheSwitchChangesNoRowData() throws Exception {
		seed();

		String[] namesOff = adapter.getSettingsNames(10);
		DBRecord alphaOff = adapter.getSettingsRecord(10, "alpha");
		Map<Long, String> byKeyOff = rowsByKey(adapter.getRecords());
		Map<Long, String> byRangeOff = rowsByKey(adapter.getRecords(10, 20));

		System.setProperty(PROP, "true");

		String[] namesOn = adapter.getSettingsNames(10);
		DBRecord alphaOn = adapter.getSettingsRecord(10, "alpha");
		Map<Long, String> byKeyOn = rowsByKey(adapter.getRecords());
		Map<Long, String> byRangeOn = rowsByKey(adapter.getRecords(10, 20));

		assertArrayEquals("the gate must never change what is read", namesOff, namesOn);
		assertEquals(rowText(alphaOff), rowText(alphaOn));
		assertEquals(byKeyOff, byKeyOn);
		assertEquals(byRangeOff, byRangeOn);
	}

	@Test
	public void testCountersTextCarriesFullScans() throws Exception {
		String text = SettingsNativeRowSwitch.countersText();
		assertTrue("counters text must start with rowReads", text.startsWith("rowReads="));
		assertTrue("counters text must carry nativeDecodes", text.contains(" nativeDecodes="));
		assertTrue("counters text must carry javaDecodes", text.contains(" javaDecodes="));
		assertTrue("counters text must carry fullScans", text.contains(" fullScans="));

		System.out.println("WIRING-COUNTS settings " + text);
	}
}
