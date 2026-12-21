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

import db.DBHandle;
import generic.test.AbstractGenericTest;
import ghidra.program.database.ProgramDB;
import ghidra.program.model.address.*;
import ghidra.program.model.lang.*;
import ghidra.program.model.listing.*;
import ghidra.program.model.symbol.SourceType;
import ghidra.program.util.DefaultLanguageService;

/**
 * LS-6 M2 (rulings D1/D2/D5): {@link FunctionNativeRowSwitch} is wired into
 * {@link FunctionAdapterV3} ({@code Function Data}) and
 * {@link ThunkFunctionAdapterV0} ({@code Thunk Functions}) for counting only.
 * <p>
 * Five obligations, all on the adapters' own call sites:
 * <ol>
 * <li>switch off: not one counter moves (the binding point is inert);</li>
 * <li>switch on: a successful create/update counts one {@code rowWrites}, each
 * iterator entry point counts one {@code rowReads};</li>
 * <li>a successful delete moves no counter (the ruling fixes the set at six, so
 * only the delete <i>refusal</i> side is counted);</li>
 * <li>the {@code nativeDecodes}/{@code javaDecodes} split follows
 * {@code ghidra.db.nativeL2IndexRow} on the one index-backed read
 * ({@code Thunk Functions#0});</li>
 * <li>enabling the switch changes no row data.</li>
 * </ol>
 * The counters are process wide, so every assertion uses a delta. The test needs
 * the native memory runtime (C7 removed the Java memory planes); without it the
 * class is skipped, exactly like the other native-only program tests.
 */
public class FunctionNativeRowWiringTest extends AbstractGenericTest {

	private static final String PROP = "ghidra.db.nativeFunctionRowCodec.enabled";
	private static final String INDEX_PROP = "ghidra.db.nativeL2IndexRow.enabled";

	private String savedProp;
	private String savedIndexProp;
	private ProgramDB program;
	private int transactionId = -1;
	private AddressFactory addressFactory;

	@Before
	public void setUp() throws Exception {
		savedProp = System.getProperty(PROP);
		savedIndexProp = System.getProperty(INDEX_PROP);
		System.clearProperty(PROP);
		System.clearProperty(INDEX_PROP);

		// C7 removed the Java memory planes: a ProgramDB cannot even be constructed
		// without a native buffer manager. Skip instead of failing when the test JVM
		// runs without the native module (same shape as RelocationNativeRowWiringTest).
		DBHandle probe = new DBHandle();
		boolean nativeReady = probe.getNativeBufferMgrHandle() != 0;
		probe.close();
		Assume.assumeTrue("native buffer manager unavailable (switch, DLL or build-id missing)",
			nativeReady);

		Language language = DefaultLanguageService.getLanguageService()
				.getLanguage(new LanguageID("Toy:BE:64:default"));
		try {
			program = new ProgramDB("ls6-m2-wiring", language, language.getDefaultCompilerSpec(),
				this);
		}
		catch (UnsupportedOperationException e) {
			Assume.assumeTrue("native memory runtime unavailable: " + e.getMessage(), false);
			return;
		}
		addressFactory = program.getAddressFactory();
		transactionId = program.startTransaction("ls6-m2-wiring");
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

	private Address addr(long offset) {
		return addressFactory.getDefaultAddressSpace().getAddress(offset);
	}

	private FunctionManagerDB functionManager() {
		return (FunctionManagerDB) program.getFunctionManager();
	}

	private Function createFunction(String name, long offset) throws Exception {
		Address entry = addr(offset);
		AddressSet body = new AddressSet(entry, entry.add(0x3f));
		Function function = program.getFunctionManager()
				.createFunction(name, entry, body, SourceType.USER_DEFINED);
		assertNotNull("function creation must succeed", function);
		return function;
	}

	private Function createThunk(String name, long offset, Function thunked) throws Exception {
		Address entry = addr(offset);
		AddressSet body = new AddressSet(entry, entry.add(0x3f));
		Function thunk = program.getFunctionManager()
				.createThunkFunction(name, program.getGlobalNamespace(), entry, body, thunked,
					SourceType.USER_DEFINED);
		assertNotNull("thunk creation must succeed", thunk);
		return thunk;
	}

	private long[] counters() {
		return new long[] { FunctionNativeRowSwitch.rowWrites(), FunctionNativeRowSwitch.rowReads(),
			FunctionNativeRowSwitch.nativeDecodes(), FunctionNativeRowSwitch.javaDecodes(),
			FunctionNativeRowSwitch.writeRefused(), FunctionNativeRowSwitch.deleteRefused() };
	}

	private String rowText() {
		Function function = program.getFunctionManager().getFunctionAt(addr(0x1000));
		return "name=" + function.getName() + " noReturn=" + function.hasNoReturn() + " stackPurge=" +
			function.getStackPurgeSize();
	}

	@Test
	public void testSwitchOffLeavesEveryCounterUntouched() throws Exception {
		long[] before = counters();

		Function function = createFunction("offFunc", 0x1000);
		function.setNoReturn(true);
		assertNotNull(functionManager().getFunctionAdapter().iterateFunctionRecords());
		createThunk("offThunk", 0x2000, function);
		functionManager().getThunkFunctionIds(((FunctionDB) function).getID());
		program.getFunctionManager().removeFunction(addr(0x2000));

		assertArrayEquals("the switch off must leave every binding point inert", before,
			counters());
	}

	@Test
	public void testSwitchOnCountsWritesAndReads() throws Exception {
		System.setProperty(PROP, "true");
		long[] before = counters();

		Function function = createFunction("mainFunc", 0x1000);
		assertEquals("createFunctionRecord", before[0] + 1, FunctionNativeRowSwitch.rowWrites());

		long writes = FunctionNativeRowSwitch.rowWrites();
		function.setNoReturn(true);
		assertEquals("updateFunctionRecord", writes + 1, FunctionNativeRowSwitch.rowWrites());

		writes = FunctionNativeRowSwitch.rowWrites();
		createThunk("mainThunk", 0x2000, function);
		assertEquals("thunk row plus function row", writes + 2,
			FunctionNativeRowSwitch.rowWrites());

		long reads = FunctionNativeRowSwitch.rowReads();
		assertNotNull(functionManager().getFunctionAdapter().iterateFunctionRecords());
		assertEquals("iterateFunctionRecords", reads + 1, FunctionNativeRowSwitch.rowReads());

		reads = FunctionNativeRowSwitch.rowReads();
		functionManager().getThunkFunctionIds(((FunctionDB) function).getID());
		assertEquals("iterateThunkRecords(long)", reads + 1, FunctionNativeRowSwitch.rowReads());

		assertEquals("no write may be refused here", before[4],
			FunctionNativeRowSwitch.writeRefused());
		assertEquals("no delete may be refused here", before[5],
			FunctionNativeRowSwitch.deleteRefused());
		System.out.println("WIRING-COUNTS adapter " + FunctionNativeRowSwitch.countersText());
	}

	@Test
	public void testSuccessfulDeleteMovesNoCounter() throws Exception {
		System.setProperty(PROP, "true");
		Function function = createFunction("delFunc", 0x1000);
		createThunk("delThunk", 0x2000, function);
		long[] before = counters();

		assertTrue("thunk delete must succeed",
			program.getFunctionManager().removeFunction(addr(0x2000)));

		assertEquals("a successful delete has no success counter", before[0],
			FunctionNativeRowSwitch.rowWrites());
		assertEquals("a successful delete is not a refusal", before[5],
			FunctionNativeRowSwitch.deleteRefused());
		assertEquals(before[4], FunctionNativeRowSwitch.writeRefused());
	}

	@Test
	public void testIndexDecodeSplitFollowsTheIndexStreamSwitch() throws Exception {
		System.setProperty(PROP, "true");
		Function function = createFunction("idxFunc", 0x1000);
		createThunk("idxThunk", 0x2000, function);
		long functionId = ((FunctionDB) function).getID();

		System.setProperty(INDEX_PROP, "true");
		long nativeDecodes = FunctionNativeRowSwitch.nativeDecodes();
		long javaDecodes = FunctionNativeRowSwitch.javaDecodes();
		functionManager().getThunkFunctionIds(functionId);
		assertEquals("nativeL2IndexRow on asks the kernel index stream", nativeDecodes + 1,
			FunctionNativeRowSwitch.nativeDecodes());
		assertEquals(javaDecodes, FunctionNativeRowSwitch.javaDecodes());

		System.setProperty(INDEX_PROP, "false");
		nativeDecodes = FunctionNativeRowSwitch.nativeDecodes();
		javaDecodes = FunctionNativeRowSwitch.javaDecodes();
		functionManager().getThunkFunctionIds(functionId);
		assertEquals("nativeL2IndexRow off asks the Java B+ tree", javaDecodes + 1,
			FunctionNativeRowSwitch.javaDecodes());
		assertEquals(nativeDecodes, FunctionNativeRowSwitch.nativeDecodes());
	}

	@Test
	public void testEnablingTheSwitchChangesNoRowData() throws Exception {
		Function function = createFunction("rowsFunc", 0x1000);
		function.setNoReturn(true);
		function.setStackPurgeSize(8);
		String before = rowText();

		System.setProperty(PROP, "true");
		assertEquals("the switch must not alter stored rows", before, rowText());
		function.setStackPurgeSize(12);

		System.setProperty(PROP, "false");
		assertEquals("a write issued with the switch on is still visible", 12,
			function.getStackPurgeSize());
		assertTrue(function.hasNoReturn());

		System.out.println("WIRING-COUNTS manager " +
			FunctionManagerDB.nativeRowWiringCounts());
	}
}
