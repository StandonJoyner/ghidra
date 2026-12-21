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
package ghidra.program.database.reloc;

import static org.junit.Assert.*;

import org.junit.*;

import db.*;
import generic.test.AbstractGenericTest;

/**
 * LS-8 M0 switch skeleton contract: {@code ghidra.db.nativeRelocationRowCodec.enabled}
 * defaults OFF and the M0 binding point only classifies {@code Relocations}; no
 * adapter is wired, so enabling it changes no behaviour today (design §3.5
 * option A, §3.6 ruling, §4.1 {@code M0}).
 * <p>
 * The switch must stay independent of the LS-5 switches
 * ({@code nativeDataTypeRowCodec} / {@code nativeDataTypeLeafRowCodec} /
 * {@code nativeDataTypeSignatureRowCodec}) and of the global
 * {@code ghidra.db.nativeTable.*} switches; this test only drives the property
 * strings so it does not depend on those packages' package-private classes.
 */
public class RelocationNativeRowSwitchTest extends AbstractGenericTest {

	private static final String PROP = "ghidra.db.nativeRelocationRowCodec.enabled";
	private static final String SPINE_PROP = "ghidra.db.nativeDataTypeRowCodec.enabled";
	private static final String LEAF_PROP = "ghidra.db.nativeDataTypeLeafRowCodec.enabled";
	private static final String SIGNATURE_PROP =
		"ghidra.db.nativeDataTypeSignatureRowCodec.enabled";
	private static final String GLOBAL_TABLE_PROP = "ghidra.db.nativeTable.enabled";

	private String saved;
	private String savedSpine;
	private String savedLeaf;
	private String savedSignature;
	private String savedGlobalTable;

	@Before
	public void setUp() {
		saved = System.getProperty(PROP);
		savedSpine = System.getProperty(SPINE_PROP);
		savedLeaf = System.getProperty(LEAF_PROP);
		savedSignature = System.getProperty(SIGNATURE_PROP);
		savedGlobalTable = System.getProperty(GLOBAL_TABLE_PROP);
		System.clearProperty(PROP);
		System.clearProperty(SPINE_PROP);
		System.clearProperty(LEAF_PROP);
		System.clearProperty(SIGNATURE_PROP);
		System.clearProperty(GLOBAL_TABLE_PROP);
	}

	@After
	public void tearDown() {
		restore(PROP, saved);
		restore(SPINE_PROP, savedSpine);
		restore(LEAF_PROP, savedLeaf);
		restore(SIGNATURE_PROP, savedSignature);
		restore(GLOBAL_TABLE_PROP, savedGlobalTable);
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
		assertEquals("ghidra.db.nativeRelocationRowCodec.enabled",
			RelocationNativeRowSwitch.ENABLED_PROP);
	}

	@Test
	public void testDefaultsOff() {
		assertFalse("relocation switch must default off (design §3.5 option A)",
			RelocationNativeRowSwitch.isEnabled());
		assertNull("the binding point stays inert while the switch is off",
			RelocationNativeRowSwitch.forSchema(RelocationDBAdapter.SCHEMA));
	}

	@Test
	public void testExplicitTrueAndFalse() {
		System.setProperty(PROP, "true");
		assertTrue(RelocationNativeRowSwitch.isEnabled());

		System.setProperty(PROP, "false");
		assertFalse(RelocationNativeRowSwitch.isEnabled());
	}

	@Test
	public void testTrimmedAndGarbageValues() {
		System.setProperty(PROP, " TRUE ");
		assertTrue("value must be trimmed before parsing",
			RelocationNativeRowSwitch.isEnabled());

		System.setProperty(PROP, "yes");
		assertFalse("non-boolean values parse as false",
			RelocationNativeRowSwitch.isEnabled());
	}

	@Test
	public void testIndependentOfLs5AndGlobalSwitches() {
		System.setProperty(SPINE_PROP, "true");
		System.setProperty(LEAF_PROP, "true");
		System.setProperty(SIGNATURE_PROP, "true");
		System.setProperty(GLOBAL_TABLE_PROP, "true");
		assertFalse("other switches on must not enable the relocation gate",
			RelocationNativeRowSwitch.isEnabled());

		System.setProperty(PROP, "true");
		assertTrue(RelocationNativeRowSwitch.isEnabled());
	}

	@Test
	public void testClassifiesTheRelocationSchema() {
		System.setProperty(PROP, "true");
		assertEquals(RelocationNativeRowSwitch.Table.RELOCATIONS,
			RelocationNativeRowSwitch.forSchema(RelocationDBAdapter.SCHEMA));
		assertTrue("Relocations keeps the long-key row shape",
			RelocationNativeRowSwitch.Table.RELOCATIONS.usesLongKeyRows());
	}

	@Test
	public void testRejectsNearMissSchemas() {
		System.setProperty(PROP, "true");
		Field[] fields = { LongField.INSTANCE, ByteField.INSTANCE, IntField.INSTANCE,
			BinaryField.INSTANCE, BinaryField.INSTANCE, StringField.INSTANCE };
		String[] names = { "Address", "Status", "Type", "Values", "Bytes", "Symbol Name" };

		assertEquals("the production shape is the positive control",
			RelocationNativeRowSwitch.Table.RELOCATIONS,
			RelocationNativeRowSwitch.forSchema(new Schema(6, "Index", fields, names)));

		assertNull("schema version must be 6",
			RelocationNativeRowSwitch.forSchema(new Schema(5, "Index", fields, names)));
		Field[] swapped = { ByteField.INSTANCE, LongField.INSTANCE, IntField.INSTANCE,
			BinaryField.INSTANCE, BinaryField.INSTANCE, StringField.INSTANCE };
		assertNull("column order is part of the identity",
			RelocationNativeRowSwitch.forSchema(new Schema(6, "Index", swapped, names)));
		String[] renamed = { "Address", "Status", "Type", "Values", "Bytes", "Note" };
		assertNull("column names are part of the identity",
			RelocationNativeRowSwitch.forSchema(new Schema(6, "Index", fields, renamed)));
		assertNull("key name is part of the identity",
			RelocationNativeRowSwitch.forSchema(new Schema(6, "Relocation ID", fields, names)));
		assertNull("a byte-key table is not the relocation cluster",
			RelocationNativeRowSwitch.forSchema(new Schema(6, ByteField.INSTANCE, "Index",
				new Field[] { StringField.INSTANCE }, new String[] { "Name" })));
		assertNull(RelocationNativeRowSwitch.forSchema(null));
	}

	/**
	 * LS-8 M2 (scope A): the counter surface reports exactly the four quantities
	 * the adapter can see, and only those. {@code maintenanceWrites} /
	 * {@code fallbackWarnings} are deliberately not mirrored here - they live in
	 * the db package and are deferred to M3.
	 */
	@Test
	public void testCounterSurfaceCoversOnlyAdapterVisibleQuantities() {
		long writes = RelocationNativeRowSwitch.rowWrites();
		long reads = RelocationNativeRowSwitch.reads();
		long nativeDecodes = RelocationNativeRowSwitch.nativeDecodes();
		long javaDecodes = RelocationNativeRowSwitch.javaDecodes();

		RelocationNativeRowSwitch.recordRowWrite();
		RelocationNativeRowSwitch.recordRead(true);
		RelocationNativeRowSwitch.recordRead(false);
		RelocationNativeRowSwitch.recordRead(false);

		assertEquals(writes + 1, RelocationNativeRowSwitch.rowWrites());
		assertEquals(reads + 3, RelocationNativeRowSwitch.reads());
		assertEquals(nativeDecodes + 1, RelocationNativeRowSwitch.nativeDecodes());
		assertEquals(javaDecodes + 2, RelocationNativeRowSwitch.javaDecodes());

		String text = RelocationNativeRowSwitch.countersText();
		assertTrue("counters text must start with rowWrites", text.startsWith("rowWrites="));
		assertTrue("counters text must carry reads", text.contains(" reads="));
		assertTrue("counters text must carry nativeDecodes", text.contains(" nativeDecodes="));
		assertTrue("counters text must carry javaDecodes", text.contains(" javaDecodes="));
		assertFalse("maintenanceWrites is deferred to M3, not reported as zero",
			text.contains("maintenanceWrites"));
		assertFalse("fallbackWarnings is deferred to M3, not reported as zero",
			text.contains("fallbackWarnings"));
	}
}
