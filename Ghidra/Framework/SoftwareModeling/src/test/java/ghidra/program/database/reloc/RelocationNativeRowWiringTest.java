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

import db.DBHandle;
import generic.test.AbstractGenericTest;
import ghidra.program.database.ProgramDB;
import ghidra.program.model.address.Address;
import ghidra.program.model.address.AddressFactory;
import ghidra.program.model.address.AddressSet;
import ghidra.program.model.lang.Language;
import ghidra.program.model.lang.LanguageID;
import ghidra.program.model.reloc.Relocation;
import ghidra.program.model.reloc.Relocation.Status;
import ghidra.program.model.reloc.RelocationTable;
import ghidra.program.util.DefaultLanguageService;

/**
 * LS-8 M2 (scope A): {@link RelocationNativeRowSwitch} is wired into
 * {@link RelocationDBAdapterV6} for counting only.
 * <p>
 * Four obligations, all on the adapter's own call sites:
 * <ol>
 * <li>switch off: not one counter moves (the binding point is inert);</li>
 * <li>switch on: a successful {@code add} counts one {@code rowWrites}, each of
 * the three {@code iterator} entry points counts one {@code reads};</li>
 * <li>the {@code nativeDecodes} / {@code javaDecodes} split follows
 * {@code ghidra.db.nativeL2IndexRow}, the switch that decides which index stream
 * the read asks for;</li>
 * <li>enabling the switch changes no data: the same rows read back identically in
 * both states (design §3.5 option A, "flipping it alone changes nothing").</li>
 * </ol>
 * The counters are process wide, so every assertion uses a delta. The test needs
 * the native memory runtime (C7 removed the Java memory planes); without it the
 * class is skipped, exactly like the other native-only program tests.
 */
public class RelocationNativeRowWiringTest extends AbstractGenericTest {

	private static final String PROP = "ghidra.db.nativeRelocationRowCodec.enabled";
	private static final String INDEX_PROP = "ghidra.db.nativeL2IndexRow.enabled";

	private String savedProp;
	private String savedIndexProp;
	private ProgramDB program;
	private int transactionId = -1;
	private Address address;
	private AddressFactory addressFactory;

	@Before
	public void setUp() throws Exception {
		savedProp = System.getProperty(PROP);
		savedIndexProp = System.getProperty(INDEX_PROP);
		System.clearProperty(PROP);
		System.clearProperty(INDEX_PROP);

		// C7 removed the Java memory planes: a ProgramDB cannot even be constructed
		// without a native buffer manager. Skip instead of failing when the test JVM
		// runs without the native module (same shape as MemoryBlockNativeReadTest).
		DBHandle probe = new DBHandle();
		boolean nativeReady = probe.getNativeBufferMgrHandle() != 0;
		probe.close();
		Assume.assumeTrue("native buffer manager unavailable (switch, DLL or build-id missing)",
			nativeReady);

		Language language = DefaultLanguageService.getLanguageService()
				.getLanguage(new LanguageID("Toy:BE:64:default"));
		try {
			program = new ProgramDB("ls8-m2-wiring", language, language.getDefaultCompilerSpec(),
				this);
		}
		catch (UnsupportedOperationException e) {
			Assume.assumeTrue("native memory runtime unavailable: " + e.getMessage(), false);
			return;
		}
		addressFactory = program.getAddressFactory();
		address = addressFactory.getDefaultAddressSpace().getAddress(0x1000);
		transactionId = program.startTransaction("ls8-m2-wiring");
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

	private RelocationTable table() {
		return program.getRelocationTable();
	}

	private Relocation addApplied() {
		return table().add(address, Status.APPLIED, 7, new long[] { 1, 2 },
			new byte[] { 1, 2, 3, 4 }, "ls8-m2");
	}

	/** Every field the five read entry points can observe, in one deterministic string. */
	private String rowText(Relocation relocation) {
		StringBuilder text = new StringBuilder();
		text.append("addr=").append(relocation.getAddress());
		text.append(" status=").append(relocation.getStatus().name());
		text.append(" type=").append(relocation.getType());
		long[] values = relocation.getValues();
		text.append(" values=");
		if (values == null) {
			text.append("null");
		}
		else {
			for (long value : values) {
				text.append(value).append(',');
			}
		}
		byte[] bytes = relocation.getBytes();
		text.append(" bytes=");
		if (bytes == null) {
			text.append("null");
		}
		else {
			for (byte value : bytes) {
				text.append(String.format("%02x", value & 0xff));
			}
		}
		text.append(" length=").append(relocation.getLength());
		text.append(" symbol=").append(relocation.getSymbolName());
		return text.toString();
	}

	@Test
	public void testSwitchOffLeavesEveryCounterUntouched() {
		long writes = RelocationNativeRowSwitch.rowWrites();
		long reads = RelocationNativeRowSwitch.reads();
		long nativeDecodes = RelocationNativeRowSwitch.nativeDecodes();
		long javaDecodes = RelocationNativeRowSwitch.javaDecodes();

		assertNotNull("the write still lands with the switch off", addApplied());
		assertTrue("the row is readable with the switch off", table().getRelocations().hasNext());
		assertTrue(table().hasRelocation(address));
		assertFalse(table().getRelocations(address).isEmpty());
		table().getRelocationAddressAfter(address);
		table().getRelocations(new AddressSet(address, address)).hasNext();

		assertEquals("switch off must not count writes", writes,
			RelocationNativeRowSwitch.rowWrites());
		assertEquals("switch off must not count reads", reads, RelocationNativeRowSwitch.reads());
		assertEquals("switch off must not count native decodes", nativeDecodes,
			RelocationNativeRowSwitch.nativeDecodes());
		assertEquals("switch off must not count java decodes", javaDecodes,
			RelocationNativeRowSwitch.javaDecodes());
	}

	@Test
	public void testSwitchOnCountsTheWriteAndEveryReadEntryPoint() {
		System.setProperty(PROP, "true");
		long writes = RelocationNativeRowSwitch.rowWrites();
		assertNotNull(addApplied());
		assertEquals("one successful adapter write", writes + 1,
			RelocationNativeRowSwitch.rowWrites());

		long reads = RelocationNativeRowSwitch.reads();
		assertTrue(table().getRelocations().hasNext());
		assertEquals("getRelocations()", reads + 1, RelocationNativeRowSwitch.reads());

		reads = RelocationNativeRowSwitch.reads();
		assertFalse(table().getRelocations(address).isEmpty());
		assertEquals("getRelocations(Address)", reads + 1, RelocationNativeRowSwitch.reads());

		reads = RelocationNativeRowSwitch.reads();
		assertTrue(table().hasRelocation(address));
		assertEquals("hasRelocation(Address)", reads + 1, RelocationNativeRowSwitch.reads());

		reads = RelocationNativeRowSwitch.reads();
		table().getRelocationAddressAfter(address);
		assertEquals("getRelocationAddressAfter(Address)", reads + 1,
			RelocationNativeRowSwitch.reads());

		reads = RelocationNativeRowSwitch.reads();
		table().getRelocations(new AddressSet(address, address)).hasNext();
		assertEquals("getRelocations(AddressSetView)", reads + 1,
			RelocationNativeRowSwitch.reads());

		System.out.println("WIRING-COUNTS adapter " + RelocationNativeRowSwitch.countersText());
	}

	@Test
	public void testDecodeSplitFollowsTheIndexStreamSwitch() {
		System.setProperty(PROP, "true");
		addApplied();

		System.setProperty(INDEX_PROP, "true");
		long nativeDecodes = RelocationNativeRowSwitch.nativeDecodes();
		long javaDecodes = RelocationNativeRowSwitch.javaDecodes();
		table().getRelocations().hasNext();
		assertEquals("nativeL2IndexRow on asks the kernel index stream", nativeDecodes + 1,
			RelocationNativeRowSwitch.nativeDecodes());
		assertEquals(javaDecodes, RelocationNativeRowSwitch.javaDecodes());

		System.setProperty(INDEX_PROP, "false");
		nativeDecodes = RelocationNativeRowSwitch.nativeDecodes();
		javaDecodes = RelocationNativeRowSwitch.javaDecodes();
		table().getRelocations().hasNext();
		assertEquals("nativeL2IndexRow off asks the Java B+ tree", javaDecodes + 1,
			RelocationNativeRowSwitch.javaDecodes());
		assertEquals(nativeDecodes, RelocationNativeRowSwitch.nativeDecodes());
	}

	@Test
	public void testEnablingTheSwitchChangesNoRowData() {
		addApplied();
		String off = rowText(table().getRelocations(address).get(0));

		System.setProperty(PROP, "true");
		String on = rowText(table().getRelocations(address).get(0));

		assertEquals("the gate must never change what is stored or read", off, on);
	}
}
