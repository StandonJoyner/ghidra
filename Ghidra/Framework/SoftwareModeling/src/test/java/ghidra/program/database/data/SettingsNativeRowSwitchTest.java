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

import org.junit.*;

import db.*;
import generic.test.AbstractGenericTest;

/**
 * LS-5d skeleton contract (design §6): {@code ghidra.db.nativeSettingsRowCodec.enabled}
 * defaults OFF, classifies exactly the two Settings schema shapes by shape only,
 * and its four read-entry counters stay inert while the switch is off. LS-5d M2
 * wires the adapter for counting only, so enabling it still changes no behaviour
 * (design §5.4 rollback clause).
 * <p>
 * The switch must stay independent of the LS-5a/5b/5c switches and of the three
 * global C7 switches ({@code ghidra.db.nativeBufferMgr.enabled} /
 * {@code ghidra.db.nativeManaged.enabled} / {@code ghidra.db.nativeTable.enabled},
 * which stay {@code true}) plus {@code ghidra.db.nativeL2IndexRow.enabled}; the
 * test only drives property strings, so it never needs the native library.
 */
public class SettingsNativeRowSwitchTest extends AbstractGenericTest {

	private static final String PROP = "ghidra.db.nativeSettingsRowCodec.enabled";
	private static final String SPINE_PROP = "ghidra.db.nativeDataTypeRowCodec.enabled";
	private static final String LEAF_PROP = "ghidra.db.nativeDataTypeLeafRowCodec.enabled";
	private static final String SIGNATURE_PROP =
		"ghidra.db.nativeDataTypeSignatureRowCodec.enabled";
	private static final String BUFFER_MGR_PROP = "ghidra.db.nativeBufferMgr.enabled";
	private static final String MANAGED_PROP = "ghidra.db.nativeManaged.enabled";
	private static final String GLOBAL_TABLE_PROP = "ghidra.db.nativeTable.enabled";
	private static final String INDEX_PROP = "ghidra.db.nativeL2IndexRow.enabled";

	private String saved;
	private String savedSpine;
	private String savedLeaf;
	private String savedSignature;
	private String savedBufferMgr;
	private String savedManaged;
	private String savedGlobalTable;
	private String savedIndex;

	@Before
	public void setUp() {
		saved = System.getProperty(PROP);
		savedSpine = System.getProperty(SPINE_PROP);
		savedLeaf = System.getProperty(LEAF_PROP);
		savedSignature = System.getProperty(SIGNATURE_PROP);
		savedBufferMgr = System.getProperty(BUFFER_MGR_PROP);
		savedManaged = System.getProperty(MANAGED_PROP);
		savedGlobalTable = System.getProperty(GLOBAL_TABLE_PROP);
		savedIndex = System.getProperty(INDEX_PROP);
		System.clearProperty(PROP);
		System.clearProperty(SPINE_PROP);
		System.clearProperty(LEAF_PROP);
		System.clearProperty(SIGNATURE_PROP);
		System.clearProperty(BUFFER_MGR_PROP);
		System.clearProperty(MANAGED_PROP);
		System.clearProperty(GLOBAL_TABLE_PROP);
		System.clearProperty(INDEX_PROP);
	}

	@After
	public void tearDown() {
		restore(PROP, saved);
		restore(SPINE_PROP, savedSpine);
		restore(LEAF_PROP, savedLeaf);
		restore(SIGNATURE_PROP, savedSignature);
		restore(BUFFER_MGR_PROP, savedBufferMgr);
		restore(MANAGED_PROP, savedManaged);
		restore(GLOBAL_TABLE_PROP, savedGlobalTable);
		restore(INDEX_PROP, savedIndex);
	}

	private static void restore(String prop, String value) {
		if (value == null) {
			System.clearProperty(prop);
		}
		else {
			System.setProperty(prop, value);
		}
	}

	@Test
	public void testPropertyNameIsStable() {
		assertEquals("ghidra.db.nativeSettingsRowCodec.enabled",
			SettingsNativeRowSwitch.ENABLED_PROP);
	}

	@Test
	public void testDefaultsOffAndClassifierIsInert() {
		assertFalse("settings switch must default off (design §6)",
			SettingsNativeRowSwitch.isEnabled());
		assertNull("the classifier stays inert while the switch is off",
			SettingsNativeRowSwitch.forSchema(SettingsDBAdapterV1.V1_SETTINGS_SCHEMA));
		assertNull("the name-table classifier stays inert while the switch is off",
			SettingsNativeRowSwitch.forSchema(SettingsDBAdapterV1.V1_NAME_TABLE_SCHEMA));
	}

	@Test
	public void testExplicitTrueAndFalse() {
		System.setProperty(PROP, "true");
		assertTrue(SettingsNativeRowSwitch.isEnabled());

		System.setProperty(PROP, "false");
		assertFalse(SettingsNativeRowSwitch.isEnabled());
	}

	@Test
	public void testTrimmedAndGarbageValues() {
		System.setProperty(PROP, " TRUE ");
		assertTrue("value must be trimmed before parsing", SettingsNativeRowSwitch.isEnabled());

		System.setProperty(PROP, "yes");
		assertFalse("non-boolean values parse as false", SettingsNativeRowSwitch.isEnabled());
	}

	@Test
	public void testIndependentOfLs5AndGlobalSwitches() {
		System.setProperty(SPINE_PROP, "true");
		System.setProperty(LEAF_PROP, "true");
		System.setProperty(SIGNATURE_PROP, "true");
		System.setProperty(BUFFER_MGR_PROP, "true");
		System.setProperty(MANAGED_PROP, "true");
		System.setProperty(GLOBAL_TABLE_PROP, "true");
		System.setProperty(INDEX_PROP, "true");
		assertFalse("other switches on must not enable the settings gate",
			SettingsNativeRowSwitch.isEnabled());

		System.setProperty(PROP, "true");
		assertTrue(SettingsNativeRowSwitch.isEnabled());
		assertEquals("the skeleton never rewrites the C7 buffer-mgr switch", "true",
			System.getProperty(BUFFER_MGR_PROP));
		assertEquals("the skeleton never rewrites the C7 managed switch", "true",
			System.getProperty(MANAGED_PROP));
		assertEquals("the skeleton never rewrites the C7 table switch", "true",
			System.getProperty(GLOBAL_TABLE_PROP));
		assertEquals("the skeleton never rewrites the index-stream switch", "true",
			System.getProperty(INDEX_PROP));
	}

	@Test
	public void testClassifiesBothProductionShapes() {
		System.setProperty(PROP, "true");
		assertEquals(SettingsNativeRowSwitch.Table.DT_SETTINGS,
			SettingsNativeRowSwitch.forSchema(SettingsDBAdapterV1.V1_SETTINGS_SCHEMA));
		assertEquals(SettingsNativeRowSwitch.Table.DT_SETTINGS_NAMES,
			SettingsNativeRowSwitch.forSchema(SettingsDBAdapterV1.V1_NAME_TABLE_SCHEMA));
	}

	/**
	 * The two main tables share one schema and the two name tables share the
	 * other, so the classifier must answer from the shape alone: equal shapes
	 * classify the same way regardless of which table they came from (design §6).
	 */
	@Test
	public void testClassifiesByShapeNotByTableName() {
		System.setProperty(PROP, "true");
		Schema mainShape = new Schema(1, "SettingsID",
			new Field[] { LongField.INSTANCE, ShortField.INSTANCE, LongField.INSTANCE,
				StringField.INSTANCE },
			new String[] { "AssociationID", "Settings Name Index", "Long Value", "String Value" });
		Schema nameShape = new Schema(1, "NameIndex", new Field[] { StringField.INSTANCE },
			new String[] { "Settings Name" });

		assertEquals(SettingsNativeRowSwitch.Table.DT_SETTINGS,
			SettingsNativeRowSwitch.forSchema(mainShape));
		assertEquals(SettingsNativeRowSwitch.Table.DT_SETTINGS_NAMES,
			SettingsNativeRowSwitch.forSchema(nameShape));
	}

	@Test
	public void testRejectsNearMissSchemas() {
		System.setProperty(PROP, "true");
		Field[] mainFields = { LongField.INSTANCE, ShortField.INSTANCE, LongField.INSTANCE,
			StringField.INSTANCE };
		String[] mainNames = { "AssociationID", "Settings Name Index", "Long Value", "String Value" };

		assertNull("schema version must be 1",
			SettingsNativeRowSwitch.forSchema(new Schema(0, "SettingsID", mainFields, mainNames)));
		Field[] swapped = { ShortField.INSTANCE, LongField.INSTANCE, LongField.INSTANCE,
			StringField.INSTANCE };
		assertNull("column order is part of the identity",
			SettingsNativeRowSwitch.forSchema(new Schema(1, "SettingsID", swapped, mainNames)));
		String[] renamed = { "AssociationID", "Settings Name Index", "Long Value", "Note" };
		assertNull("column names are part of the identity",
			SettingsNativeRowSwitch.forSchema(new Schema(1, "SettingsID", mainFields, renamed)));
		assertNull("key name is part of the identity",
			SettingsNativeRowSwitch.forSchema(new Schema(1, "SettingsID",
				new Field[] { StringField.INSTANCE }, new String[] { "Settings Name" })));
		assertNull("the name-table classifier must not take the 4-column main shape",
			SettingsNativeRowSwitch.forSchema(new Schema(1, "NameIndex", mainFields, mainNames)));
		assertNull("a byte-key Settings table is not a 0x03 long-key table",
			SettingsNativeRowSwitch.forSchema(new Schema(1, ByteField.INSTANCE, "SettingsID",
				mainFields, mainNames)));

		// Design §6 negative controls: the two sibling key=4 tables must never classify.
		Schema properties = new Schema(0, StringField.INSTANCE, "Name",
			new Field[] { ByteField.INSTANCE, StringField.INSTANCE, IntField.INSTANCE },
			new String[] { "Type", "Object Class", "Version" });
		assertNull("Properties is out of this slice (design §1.6 item 8)",
			SettingsNativeRowSwitch.forSchema(properties));
		Schema dataTypeManager = new Schema(0, StringField.INSTANCE, "Key",
			new Field[] { StringField.INSTANCE }, new String[] { "Value" });
		assertNull("the DataTypeManager version map is out of this slice (design §1.6 item 7)",
			SettingsNativeRowSwitch.forSchema(dataTypeManager));

		assertNull(SettingsNativeRowSwitch.forSchema(null));
	}

	@Test
	public void testSwitchOffLeavesEveryCounterInert() {
		assertFalse(SettingsNativeRowSwitch.isEnabled());
		long reads = SettingsNativeRowSwitch.rowReads();
		long nativeDecodes = SettingsNativeRowSwitch.nativeDecodes();
		long javaDecodes = SettingsNativeRowSwitch.javaDecodes();
		long fullScans = SettingsNativeRowSwitch.fullScans();
		String textBefore = SettingsNativeRowSwitch.countersText();

		SettingsNativeRowSwitch.recordRowRead();
		SettingsNativeRowSwitch.recordIndexDecode(true);
		SettingsNativeRowSwitch.recordIndexDecode(false);
		SettingsNativeRowSwitch.recordFullScan();

		assertEquals("the switch off must leave rowReads inert", reads,
			SettingsNativeRowSwitch.rowReads());
		assertEquals("the switch off must leave nativeDecodes inert", nativeDecodes,
			SettingsNativeRowSwitch.nativeDecodes());
		assertEquals("the switch off must leave javaDecodes inert", javaDecodes,
			SettingsNativeRowSwitch.javaDecodes());
		assertEquals("the switch off must leave fullScans inert", fullScans,
			SettingsNativeRowSwitch.fullScans());
		assertEquals("the switch off must not change the counter text", textBefore,
			SettingsNativeRowSwitch.countersText());
	}

	@Test
	public void testSwitchOnCountsEveryCell() {
		System.setProperty(PROP, "true");
		long reads = SettingsNativeRowSwitch.rowReads();
		long nativeDecodes = SettingsNativeRowSwitch.nativeDecodes();
		long javaDecodes = SettingsNativeRowSwitch.javaDecodes();
		long fullScans = SettingsNativeRowSwitch.fullScans();

		SettingsNativeRowSwitch.recordRowRead();
		assertEquals(reads + 1, SettingsNativeRowSwitch.rowReads());

		SettingsNativeRowSwitch.recordIndexDecode(true);
		assertEquals("the kernel index stream is the native bucket", nativeDecodes + 1,
			SettingsNativeRowSwitch.nativeDecodes());
		assertEquals(javaDecodes, SettingsNativeRowSwitch.javaDecodes());

		SettingsNativeRowSwitch.recordIndexDecode(false);
		assertEquals("the Java B+ tree stream is the java bucket", javaDecodes + 1,
			SettingsNativeRowSwitch.javaDecodes());
		assertEquals(nativeDecodes + 1, SettingsNativeRowSwitch.nativeDecodes());

		SettingsNativeRowSwitch.recordFullScan();
		assertEquals("addAllValues has its own full-scan bucket", fullScans + 1,
			SettingsNativeRowSwitch.fullScans());

		String text = SettingsNativeRowSwitch.countersText();
		assertTrue("counters text must start with rowReads", text.startsWith("rowReads="));
		assertTrue("counters text must carry nativeDecodes", text.contains(" nativeDecodes="));
		assertTrue("counters text must carry javaDecodes", text.contains(" javaDecodes="));
		assertTrue("counters text must carry fullScans", text.contains(" fullScans="));

		System.out.println("WIRING-COUNTS settings " + SettingsNativeRowSwitch.countersText());
	}

	@Test
	public void testSwitchOffLeavesWriteCountersInert() {
		assertFalse(SettingsNativeRowSwitch.isEnabled());
		long writes = SettingsNativeRowSwitch.rowWrites();
		long deletes = SettingsNativeRowSwitch.rowDeletes();
		long nameWrites = SettingsNativeRowSwitch.nameWrites();
		long bulkClears = SettingsNativeRowSwitch.bulkClears();
		long rangeDeletes = SettingsNativeRowSwitch.rangeDeletes();
		String textBefore = SettingsNativeRowSwitch.countersText();

		SettingsNativeRowSwitch.recordRowWrite();
		SettingsNativeRowSwitch.recordRowDelete();
		SettingsNativeRowSwitch.recordNameWrite();
		SettingsNativeRowSwitch.recordBulkClear();
		SettingsNativeRowSwitch.recordRangeDelete();

		assertEquals("the switch off must leave rowWrites inert", writes,
			SettingsNativeRowSwitch.rowWrites());
		assertEquals("the switch off must leave rowDeletes inert", deletes,
			SettingsNativeRowSwitch.rowDeletes());
		assertEquals("the switch off must leave nameWrites inert", nameWrites,
			SettingsNativeRowSwitch.nameWrites());
		assertEquals("the switch off must leave bulkClears inert", bulkClears,
			SettingsNativeRowSwitch.bulkClears());
		assertEquals("the switch off must leave rangeDeletes inert", rangeDeletes,
			SettingsNativeRowSwitch.rangeDeletes());
		assertEquals("the switch off must not change the counter text", textBefore,
			SettingsNativeRowSwitch.countersText());
	}

	@Test
	public void testSwitchOnCountsEveryWriteCell() {
		System.setProperty(PROP, "true");
		long writes = SettingsNativeRowSwitch.rowWrites();
		long deletes = SettingsNativeRowSwitch.rowDeletes();
		long nameWrites = SettingsNativeRowSwitch.nameWrites();
		long bulkClears = SettingsNativeRowSwitch.bulkClears();
		long rangeDeletes = SettingsNativeRowSwitch.rangeDeletes();
		long reads = SettingsNativeRowSwitch.rowReads();

		SettingsNativeRowSwitch.recordRowWrite();
		assertEquals(writes + 1, SettingsNativeRowSwitch.rowWrites());
		assertEquals("a row write must not look like a read", reads,
			SettingsNativeRowSwitch.rowReads());

		SettingsNativeRowSwitch.recordRowDelete();
		assertEquals(deletes + 1, SettingsNativeRowSwitch.rowDeletes());

		SettingsNativeRowSwitch.recordNameWrite();
		assertEquals("the intern row has its own bucket", nameWrites + 1,
			SettingsNativeRowSwitch.nameWrites());
		assertEquals(writes + 1, SettingsNativeRowSwitch.rowWrites());

		SettingsNativeRowSwitch.recordBulkClear();
		assertEquals(bulkClears + 1, SettingsNativeRowSwitch.bulkClears());

		SettingsNativeRowSwitch.recordRangeDelete();
		assertEquals(rangeDeletes + 1, SettingsNativeRowSwitch.rangeDeletes());

		String text = SettingsNativeRowSwitch.countersText();
		assertTrue("counters text must keep the read counters first", text.startsWith("rowReads="));
		assertTrue("counters text must carry rowWrites", text.contains(" rowWrites="));
		assertTrue("counters text must carry rowDeletes", text.contains(" rowDeletes="));
		assertTrue("counters text must carry nameWrites", text.contains(" nameWrites="));
		assertTrue("counters text must carry bulkClears", text.contains(" bulkClears="));
		assertTrue("counters text must carry rangeDeletes", text.contains(" rangeDeletes="));

		System.out.println("WIRING-COUNTS settings-write " + SettingsNativeRowSwitch.countersText());
	}
}
