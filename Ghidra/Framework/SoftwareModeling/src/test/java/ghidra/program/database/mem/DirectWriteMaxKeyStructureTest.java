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
package ghidra.program.database.mem;

import static org.junit.Assert.*;
import static org.junit.Assume.assumeTrue;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.lang.reflect.Method;
import java.util.*;

import org.junit.*;

import db.*;
import generic.test.AbstractGenericTest;
import ghidra.program.database.ProgramDB;
import ghidra.program.database.map.AddressMapDB;
import ghidra.program.model.address.*;
import ghidra.program.model.lang.*;
import ghidra.program.model.mem.MemoryBlock;
import ghidra.program.util.DefaultLanguageService;
import ghidra.util.Lock;
import ghidra.util.task.TaskMonitor;

/**
 * G1 direct-write seam, memory-structure half (D015/D018): {@code runStructure}
 * writes both row tables through the kernel, and the kernel raises and persists
 * each table's high-water mark (master column 7). The Java mirror was raised
 * only by {@code putRecord}, so a save wrote the stale mark back, a reopen read
 * it through {@code gn_table_bind_master}, and the next split's fresh key
 * named a row the previous split had written - {@code put} is
 * insert-or-replace, so that row was silently replaced.
 * <p>
 * {@code resetNativeStorage()} drops the kernel handle exactly the way a
 * reopen does: the next {@code Table.getKey()} re-binds the master record and
 * hands out {@code column 7 + 1}. The test therefore asserts (a) the mirror is
 * already level with the kernel when the transaction commits, (b) the flushed
 * mark is the kernel's, and (c) the second split appends a row instead of
 * replacing the first split's.
 * <p>
 * Skipped unless the native buffer manager and table projection are active
 * ({@code -I docs/programdb/tools/native-table.init.gradle}).
 */
public class DirectWriteMaxKeyStructureTest extends AbstractGenericTest {

	static final String SWITCH = "ghidra.db.nativeMem.enabled";
	static final String TABLE_SWITCH = "ghidra.db.nativeTable.enabled";

	private static final long BASE = 0x20000000L;
	private static final String MEMORY_BLOCKS = "Memory Blocks";
	private static final String SUB_BLOCKS = "Sub Memory Blocks";

	private ProgramDB program;
	private int ptxID;
	private AddressFactory addressFactory;
	private AddressMapDB addrMap;
	private Lock lock;

	@Before
	public void setUp() throws Exception {
		Language language = getLanguage("Toy:BE:64:default");
		program = new ProgramDB("Test", language, language.getDefaultCompilerSpec(), this);
		ptxID = program.startTransaction("test");
		addressFactory = language.getAddressFactory();
		addrMap = program.getAddressMap();
		lock = new Lock("Test");
	}

	@After
	public void tearDown() throws Exception {
		System.clearProperty(SWITCH);
		System.clearProperty(TABLE_SWITCH);
		program.endTransaction(ptxID, true);
		program.release(this);
	}

	/**
	 * D018/D015: the split's keys are adopted before the commit, the flushed mark
	 * is the kernel's, and a second split after the native storage re-opens adds
	 * rows instead of overwriting the first split's block/sub rows.
	 */
	@Test
	public void testSplitKeepsTheMarksAndTheReopenedSplitAppends() throws Exception {
		try (Opened side = open()) {
			assumeTrue("the native buffer manager must be active", side.mgr != 0);
			MemoryMapDB memory = side.mem;
			Table blocks = side.handle.getTable(MEMORY_BLOCKS);
			Table subs = side.handle.getTable(SUB_BLOCKS);
			assertNotNull("the memory row tables must exist", blocks);
			assertNotNull(subs);

			// One transaction: create (C11 already adopts its keys) then split
			// (runStructure), which is the state that used to leave the mirror
			// behind.
			MemoryBlock block = memory.createInitializedBlock("A", address(BASE),
				new ByteArrayInputStream(fill(0x5a, 0x400)), 0x400, TaskMonitor.DUMMY, false);
			long blockKey = ((MemoryBlockDB) block).getID();
			memory.split(block, address(BASE + 0x200));
			MemoryBlock second = memory.getBlock(address(BASE + 0x200));
			assertNotNull("the split must add a block", second);
			long secondKey = ((MemoryBlockDB) second).getID();
			assertTrue("a split gives the new half a fresh key", secondKey > blockKey);

			// D015 before the flush: the mirror is already level with the kernel.
			// getKey() asks the kernel (mark + 1), getMaxKey() is the mirror the
			// flush writes, so these must agree.
			assertEquals("the split's block key must be adopted before the save",
				blocks.getKey() - 1, blocks.getMaxKey());
			assertEquals("the split's sub keys must be adopted before the save",
				subs.getKey() - 1, subs.getMaxKey());
			assertEquals(secondKey, blocks.getMaxKey());

			side.commit(); // MasterTable.flush()

			// "Reopen" the native storage: the next getKey() re-binds the master
			// record and reports the mark the flush persisted. Before the fix this
			// was the pre-split mark, so it named the row the split just wrote.
			resetNativeStorage(blocks);
			resetNativeStorage(subs);
			assertEquals("the flush must persist the kernel's block mark", secondKey + 1,
				blocks.getKey());
			assertEquals("the flush must persist the mirror's block mark", blocks.getMaxKey(),
				blocks.getKey() - 1);
			assertEquals("the flush must persist the mirror's sub mark", subs.getMaxKey(),
				subs.getKey() - 1);

			int blocksBefore = blocks.getRecordCount();
			int subsBefore = subs.getRecordCount();
			long subKeyOfSecond = keyOfFirstSubRow(subs, secondKey);
			assertTrue("the first split's block must own a sub row", subKeyOfSecond >= 0);

			side.begin();
			MemoryBlock reopened = memory.getBlock(address(BASE + 0x200));
			assertNotNull("the first split's block must be readable after the commit", reopened);
			// The offset must fall inside a sub row, not on a boundary: the kernel
			// re-parents whole rows that start at or after the seam and only mints a
			// fresh sub key for the row the seam cuts (mem_struct.rs "cut (or moved
			// whole on a boundary)"). With maxSubBlockSize 16 the sub rows are 16
			// bytes, so 0x100 is a boundary and 0x108 is inside one.
			memory.split(reopened, address(BASE + 0x308));
			side.commit();

			assertEquals("the reopened split must add one block row, not replace one",
				blocksBefore + 1, blocks.getRecordCount());
			assertEquals("the reopened split must add one sub row, not replace one",
				subsBefore + 1, subs.getRecordCount());
			assertNotNull("the first split's block row must survive", blocks.getRecord(secondKey));
			assertNotNull("the first split's sub row must survive",
				subs.getRecord(subKeyOfSecond));
			assertNoOrphanSubRows(blocks, subs);
		}
	}

	/* ==================== fixtures ==================== */

	private Opened open() throws Exception {
		// C7: native is the only runtime.
		System.setProperty(SWITCH, "true");
		// the structure operations route through the kernel, which needs the table projection
		System.setProperty(TABLE_SWITCH, "true");
		DBHandle handle = new DBHandle();
		// the adapter creates its tables in the constructor, so the transaction must be open first
		long txID = handle.startTransaction();
		long mgr = handle.getNativeBufferMgrHandle();
		MemoryMapDB memory = new MemoryMapDB(handle, addrMap, true, lock);
		MemoryMapDBAdapter adapter = new MemoryMapDBAdapterV3(handle, memory, 16, true);
		memory.init(adapter, new FileBytesAdapterV0(handle, true));
		memory.setDomainObject(program);
		// The switches stay on for the rest of the test: resetNativeStorage() (the
		// reopen) clears the storage selection, and the re-selection must land on the
		// native backend again or the row tables lose their kernel projection and the
		// second split can not run. tearDown() clears them.
		return new Opened(memory, adapter, handle, mgr, txID);
	}

	/** The sub row whose `Parent ID` is `blockKey`, or -1 when none exists. */
	private static long keyOfFirstSubRow(Table subs, long blockKey) throws IOException {
		for (RecordIterator it = subs.iterator(); it.hasNext();) {
			DBRecord record = it.next();
			if (record.getLongValue(MemoryMapDBAdapterV3.V3_SUB_PARENT_ID_COL) == blockKey) {
				return record.getKey();
			}
		}
		return -1;
	}

	/** Every sub row must name a block row that exists (DA232's orphan rule). */
	private static void assertNoOrphanSubRows(Table blocks, Table subs) throws IOException {
		for (RecordIterator it = subs.iterator(); it.hasNext();) {
			DBRecord record = it.next();
			long parent = record.getLongValue(MemoryMapDBAdapterV3.V3_SUB_PARENT_ID_COL);
			assertNotNull("sub row " + record.getKey() + " names missing block " + parent,
				blocks.getRecord(parent));
		}
	}

	/**
	 * {@code Table.resetNativeStorage} is package private in {@code db}; dropping
	 * the handle is exactly what a reopen does to it - the next key allocation
	 * re-binds the master record and reads column 7 again.
	 */
	private static void resetNativeStorage(Table table) throws Exception {
		Method method = Table.class.getDeclaredMethod("resetNativeStorage");
		method.setAccessible(true);
		method.invoke(table);
	}

	private static byte[] fill(int value, int length) {
		byte[] bytes = new byte[length];
		Arrays.fill(bytes, (byte) value);
		return bytes;
	}

	private Address address(long offset) {
		return addressFactory.getDefaultAddressSpace().getAddress(offset);
	}

	private static Language getLanguage(String languageName) throws LanguageNotFoundException {
		return DefaultLanguageService.getLanguageService().getLanguage(new LanguageID(languageName));
	}

	private static final class Opened implements AutoCloseable {
		final MemoryMapDB mem;
		final MemoryMapDBAdapter adapter;
		final DBHandle handle;
		final long mgr;
		private long txID;
		private boolean txOpen;

		Opened(MemoryMapDB mem, MemoryMapDBAdapter adapter, DBHandle handle, long mgr,
				long txID) {
			this.mem = mem;
			this.adapter = adapter;
			this.handle = handle;
			this.mgr = mgr;
			this.txID = txID;
			this.txOpen = true;
		}

		void begin() throws Exception {
			txID = handle.startTransaction();
			txOpen = true;
		}

		void commit() throws Exception {
			if (txOpen) {
				handle.endTransaction(txID, true);
				txOpen = false;
			}
		}

		@Override
		public void close() throws Exception {
			commit();
			handle.close();
		}
	}
}
