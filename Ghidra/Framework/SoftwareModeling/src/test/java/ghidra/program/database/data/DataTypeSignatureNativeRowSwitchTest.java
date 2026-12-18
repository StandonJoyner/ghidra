/* ###
 * IP: GHIDRA
 *
 * Licensed under the Apache License, Version 2.0 (the "License"); you may not use this file except in compliance with the License. You may obtain a copy of the License at
 *
 *      http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software distributed under the License is distributed on an "AS IS" BASIS, WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied. See the License for the specific language governing permissions and limitations under the License.
 */
package ghidra.program.database.data;

import static org.junit.Assert.*;

import org.junit.*;

import db.Field;
import db.LongField;
import db.Schema;
import db.StringField;
import generic.test.AbstractGenericTest;

/**
 * LS-5c M1 switch skeleton contract (contract §10.5 rollback clause):
 * {@code ghidra.db.nativeDataTypeSignatureRowCodec.enabled} defaults OFF; the
 * M1 binding point only classifies the three signature-cluster tables, and no
 * codec is wired yet, so enabling it changes no behaviour today.
 * <p>
 * The switch is independent of the LS-5a spine switch
 * ({@code ghidra.db.nativeDataTypeRowCodec.enabled}) and the LS-5b leaf switch
 * ({@code ghidra.db.nativeDataTypeLeafRowCodec.enabled}); enabling one must not
 * imply another.
 */
public class DataTypeSignatureNativeRowSwitchTest extends AbstractGenericTest {

	private static final String PROP = "ghidra.db.nativeDataTypeSignatureRowCodec.enabled";
	private static final String SPINE_PROP = "ghidra.db.nativeDataTypeRowCodec.enabled";
	private static final String LEAF_PROP = "ghidra.db.nativeDataTypeLeafRowCodec.enabled";
	private String saved;
	private String savedSpine;
	private String savedLeaf;

	@Before
	public void setUp() {
		saved = System.getProperty(PROP);
		savedSpine = System.getProperty(SPINE_PROP);
		savedLeaf = System.getProperty(LEAF_PROP);
		System.clearProperty(PROP);
		System.clearProperty(SPINE_PROP);
		System.clearProperty(LEAF_PROP);
	}

	@After
	public void tearDown() {
		restore(PROP, saved);
		restore(SPINE_PROP, savedSpine);
		restore(LEAF_PROP, savedLeaf);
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
	public void testDefaultsOff() {
		assertFalse("signature switch must default off (contract §10.5 rollback)",
			DataTypeSignatureNativeRowSwitch.isEnabled());
		assertNull("the binding point stays inert while the switch is off",
			DataTypeSignatureNativeRowSwitch.forSchema(
				FunctionDefinitionDBAdapterV2.V2_FUN_DEF_SCHEMA));
	}

	@Test
	public void testExplicitTrueAndFalse() {
		System.setProperty(PROP, "true");
		assertTrue(DataTypeSignatureNativeRowSwitch.isEnabled());

		System.setProperty(PROP, "false");
		assertFalse(DataTypeSignatureNativeRowSwitch.isEnabled());
	}

	@Test
	public void testTrimmedAndGarbageValues() {
		System.setProperty(PROP, " TRUE ");
		assertTrue("value must be trimmed before parsing",
			DataTypeSignatureNativeRowSwitch.isEnabled());

		System.setProperty(PROP, "yes");
		assertFalse("non-boolean values parse as false",
			DataTypeSignatureNativeRowSwitch.isEnabled());
	}

	@Test
	public void testIndependentOfSpineAndLeafSwitches() {
		System.setProperty(SPINE_PROP, "true");
		System.setProperty(LEAF_PROP, "true");
		assertFalse("spine/leaf switches on must not enable the signature codec",
			DataTypeSignatureNativeRowSwitch.isEnabled());

		System.setProperty(PROP, "true");
		assertTrue(DataTypeNativeRowSwitch.isEnabled());
		assertTrue(DataTypeLeafNativeRowSwitch.isEnabled());
	}

	@Test
	public void testClassifiesTheThreeSignatureSchemas() {
		System.setProperty(PROP, "true");
		assertEquals(DataTypeSignatureNativeRowSwitch.Table.FUNCTION_DEFINITIONS,
			DataTypeSignatureNativeRowSwitch.forSchema(
				FunctionDefinitionDBAdapterV2.V2_FUN_DEF_SCHEMA));
		assertEquals(DataTypeSignatureNativeRowSwitch.Table.FUNCTION_PARAMETERS,
			DataTypeSignatureNativeRowSwitch.forSchema(
				FunctionParameterAdapterV1.V1_PARAMETER_SCHEMA));
		assertEquals(DataTypeSignatureNativeRowSwitch.Table.CALLING_CONVENTIONS,
			DataTypeSignatureNativeRowSwitch.forSchema(
				CallingConventionDBAdapterV0.V0_CALLING_CONVENTION_SCHEMA));
	}

	@Test
	public void testLongKeyTablesReuseTheExistingRowShape() {
		System.setProperty(PROP, "true");
		assertTrue(DataTypeSignatureNativeRowSwitch.Table.FUNCTION_DEFINITIONS.usesLongKeyRows());
		assertTrue(DataTypeSignatureNativeRowSwitch.Table.FUNCTION_PARAMETERS.usesLongKeyRows());
		assertFalse("Calling Conventions is the byte-key table",
			DataTypeSignatureNativeRowSwitch.Table.CALLING_CONVENTIONS.usesLongKeyRows());
	}

	@Test
	public void testUnknownSchemaIsNotSelected() {
		System.setProperty(PROP, "true");
		Schema other = new Schema(0, LongField.INSTANCE, "Other",
			new Field[] { StringField.INSTANCE }, new String[] { "Name" });
		assertNull(DataTypeSignatureNativeRowSwitch.forSchema(other));
		assertNull(DataTypeSignatureNativeRowSwitch.forSchema(null));
	}
}
