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
package ghidra.program.database.function;

import static org.junit.Assert.*;

import org.junit.*;

import generic.test.AbstractGenericTest;

/**
 * LS-6 M0 switch skeleton contract (design §3.8, DA219 ruling 5):
 * {@code ghidra.db.nativeFunctionRowCodec.enabled} defaults OFF and has no
 * product call site, so reading it or flipping it changes no behaviour.
 * <p>
 * The switch must stay independent of the LS-5/LS-8 domain switches and of
 * the global {@code ghidra.db.nativeTable.*} switches; this test only drives
 * the property string so it does not depend on those packages'
 * package-private classes.
 */
public class FunctionNativeRowSwitchTest extends AbstractGenericTest {

	private static final String PROP = "ghidra.db.nativeFunctionRowCodec.enabled";
	private String saved;

	@Before
	public void setUp() {
		saved = System.getProperty(PROP);
		System.clearProperty(PROP);
	}

	@After
	public void tearDown() {
		if (saved == null) {
			System.clearProperty(PROP);
		}
		else {
			System.setProperty(PROP, saved);
		}
	}

	@Test
	public void testPropertyNameIsStable() {
		assertEquals("ghidra.db.nativeFunctionRowCodec.enabled",
			FunctionNativeRowSwitch.ENABLED_PROP);
	}

	@Test
	public void testDefaultsOffWhenKeyAbsent() {
		assertNull(System.getProperty(PROP));
		assertFalse("function switch must default off (DA219 ruling 5)",
			FunctionNativeRowSwitch.isEnabled());
	}

	@Test
	public void testExplicitTrueAndFalse() {
		System.setProperty(PROP, "true");
		assertTrue(FunctionNativeRowSwitch.isEnabled());

		System.setProperty(PROP, "false");
		assertFalse(FunctionNativeRowSwitch.isEnabled());
	}

	@Test
	public void testTrimmedAndGarbageValues() {
		System.setProperty(PROP, " TRUE ");
		assertTrue("value must be trimmed before parsing",
			FunctionNativeRowSwitch.isEnabled());

		System.setProperty(PROP, "yes");
		assertFalse("non-boolean values parse as false",
			FunctionNativeRowSwitch.isEnabled());

		System.setProperty(PROP, "");
		assertFalse("an empty value parses as false without throwing",
			FunctionNativeRowSwitch.isEnabled());
	}
}
