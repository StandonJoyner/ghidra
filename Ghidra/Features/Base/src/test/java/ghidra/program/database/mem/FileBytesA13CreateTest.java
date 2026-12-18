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
import java.util.Arrays;
import java.util.List;

import org.junit.*;

import db.*;
import db.buffers.BufferMgr;
import db.buffers.DataBuffer;
import generic.test.AbstractGenericTest;
import ghidra.program.database.ProgramBuilder;
import ghidra.program.database.ProgramDB;
import ghidra.util.Msg;
import ghidra.util.task.TaskMonitor;

/**
 * LS-4 A13 W2 differential: the same {@code File Bytes} row is created twice,
 * once with {@code ghidra.db.nativeA13Write.enabled} off (Java oracle) and once
 * with it on (kernel), and the stored row bodies are compared byte for byte.
 * <p>
 * Switch on is an explicit failure when the kernel is unavailable, so every test
 * is skipped rather than silently falling back when the DLL is missing. The
 * Java-side write path stays the untouched reference: the switch-off program is
 * the same code that shipped before this change.
 */
public class FileBytesA13CreateTest extends AbstractGenericTest {

	/** The switch the production code reads, kept here so one place changes if it moves. */
	static final String SWITCH = "ghidra.db.nativeA13Write.enabled";

	private static final String FILENAME = "a13-differential.bin";
	private static final long FILE_OFFSET = 0x1234L;
	private static final int FILE_SIZE = 256;

	/**
	 * Constant upper bound for the row-storage buffers a create adds on top of
	 * its data buffers: one B-tree leaf for the first row, plus a possible
	 * master/var-record buffer and one split. It is independent of the file size
	 * and of the layer count, which is what makes the delta O(buffers).
	 */
	private static final int TABLE_BUFFER_SLACK = 4;

	private static String ambientSwitch;

	private ProgramBuilder javaBuilder;
	private ProgramBuilder nativeBuilder;
	private ProgramDB javaProgram;
	private ProgramDB nativeProgram;
	private byte[] content;

	@Before
	public void setUp() throws Exception {
		ambientSwitch = System.getProperty(SWITCH);
		content = new byte[FILE_SIZE];
		for (int i = 0; i < content.length; i++) {
			content[i] = (byte) i;
		}

		// The oracle program is built while the switch is off, so its row is
		// written by the unchanged Java SCHEMA.createRecord + putRecord path.
		System.setProperty(SWITCH, "false");
		javaBuilder = new ProgramBuilder("A13Java", ProgramBuilder._TOY64_BE, this);
		javaProgram = javaBuilder.getProgram();

		System.setProperty(SWITCH, "true");
		assumeTrue("native A13 write kernel is not available", NativeA13Write.isAvailable());
		nativeBuilder = new ProgramBuilder("A13Native", ProgramBuilder._TOY64_BE, this);
		nativeProgram = nativeBuilder.getProgram();
	}

	@After
	public void tearDown() {
		if (ambientSwitch == null) {
			System.clearProperty(SWITCH);
		}
		else {
			System.setProperty(SWITCH, ambientSwitch);
		}
		if (javaBuilder != null) {
			javaBuilder.dispose();
		}
		if (nativeBuilder != null) {
			nativeBuilder.dispose();
		}
	}

	/**
	 * The kernel row must be the same five column bytes the Java encoder writes,
	 * and the read-back {@code FileBytes} must expose the same metadata.
	 */
	@Test
	public void createWritesTheSameRowAsTheJavaPath() throws Exception {
		int javaTx = javaProgram.startTransaction("java create");
		int nativeTx = nativeProgram.startTransaction("native create");
		try {
			FileBytes javaFile = create(javaProgram, FILENAME, FILE_OFFSET, FILE_SIZE);
			FileBytes nativeFile = create(nativeProgram, FILENAME, FILE_OFFSET, FILE_SIZE);

			assertEquals("the same key must be allocated", javaFile.getId(), nativeFile.getId());
			assertEquals("filename", javaFile.getFilename(), nativeFile.getFilename());
			assertEquals("file offset", javaFile.getFileOffset(), nativeFile.getFileOffset());
			assertEquals("size", javaFile.getSize(), nativeFile.getSize());

			DBRecord javaRow = row(javaProgram, javaFile.getId());
			DBRecord nativeRow = row(nativeProgram, nativeFile.getId());
			assertArrayEquals("the kernel row body must match the Java encoder",
				rowBody(javaRow), rowBody(nativeRow));

			assertArrayEquals("the original bytes must round-trip", content,
				originalBytes(nativeFile));
			assertEquals("one row per file", 1, table(nativeProgram).getRecordCount());
			// T2 (#1): the create's out_root is adopted by the table, so the
			// master record (flushed at commit) names the real tree.
			assertTrue("the kernel create must publish a root",
				table(nativeProgram).getRootBufferIdForNative() >= 0);
		}
		finally {
			nativeProgram.endTransaction(nativeTx, true);
			javaProgram.endTransaction(javaTx, true);
		}
	}

	/**
	 * Two creates in the same transaction must not collide: the kernel resolves
	 * {@code maxKey + 1}, then the first put raises the mark.
	 */
	@Test
	public void consecutiveCreatesGetTheNextKeyInOneTransaction() throws Exception {
		int tx = nativeProgram.startTransaction("two creates");
		try {
			FileBytes first = create(nativeProgram, "first.bin", 0, 32);
			FileBytes second = create(nativeProgram, "second.bin", 32, 64);

			assertEquals(0L, first.getId());
			assertEquals(1L, second.getId());
			assertEquals(2, table(nativeProgram).getRecordCount());
			assertEquals("second.bin", second.getFilename());
			assertEquals(32L, second.getFileOffset());
			assertEquals(64L, second.getSize());
			assertArrayEquals("the second row must remain readable",
				Arrays.copyOf(content, 64), originalBytes(second));
			assertTrue("both creates must have published a root",
				table(nativeProgram).getRootBufferIdForNative() >= 0);
		}
		finally {
			nativeProgram.endTransaction(tx, true);
		}
	}

	/**
	 * The write counters keep their meaning: one create, one original buffer and
	 * one layered buffer per layer - never one layered slot per byte.
	 * <p>
	 * A03 allocation cross-check: {@link BufferMgr#getAllocatedBufferCount()} and
	 * {@link BufferMgr#getFreeBufferCount()} are measured across the same create.
	 * Both come from the buffer index provider - allocated is
	 * {@code indexCount - freeIndexCount} and free is {@code freeIndexCount}
	 * ({@code BufferMgr.java:2177} and {@code :2193}; {@code IndexProvider}
	 * allocates one index per buffer and either pops a free index or grows the
	 * index count, {@code IndexProvider.java:71-76}). A create allocates one
	 * original and one layered data buffer per layer
	 * ({@code FileBytesAdapterV0.java:224} and {@code :184}) plus a constant
	 * number of row-storage nodes ({@code NodeCache::create} allocates one buffer
	 * per node), so the delta is O(buffers), not O(size).
	 */
	@Test
	public void nativeCreateKeepsTheLayerAccounting() throws Exception {
		int tx = nativeProgram.startTransaction("counters");
		try {
			BufferMgr mgr = bufferMgr(nativeProgram);
			int allocatedBefore = mgr.getAllocatedBufferCount();
			int freeBefore = mgr.getFreeBufferCount();
			String before = NativeWriteCounters.summary();
			create(nativeProgram, FILENAME, 0, FILE_SIZE);
			String after = NativeWriteCounters.summary();
			int allocatedAfter = mgr.getAllocatedBufferCount();
			int freeAfter = mgr.getFreeBufferCount();

			assertEquals("one create", 1, counter(after, "fileBytesCreate") -
				counter(before, "fileBytesCreate"));
			assertEquals("size accounting", FILE_SIZE, counter(after, "fileBytesBytes") -
				counter(before, "fileBytesBytes"));
			long buffers = counter(after, "fileBytesBuffers") -
				counter(before, "fileBytesBuffers");
			long layered = counter(after, "fileBytesLayered") -
				counter(before, "fileBytesLayered");
			assertEquals("one original layer for this size", 1, buffers);
			assertEquals("layered slots are per buffer, not per byte", buffers, layered);

			int dataNodes = allocatedDataNodes(nativeProgram, 0);
			int chains = (int) (buffers + layered);
			int allocated = allocatedAfter - allocatedBefore;
			int freed = freeAfter - freeBefore;
			Msg.info(this, "A03 buffer delta (size=" + FILE_SIZE + "): allocated=" + allocated +
				" free=" + freed + " dataNodes=" + dataNodes + " chains=" + chains);
			assertAllocationDelta("single create", dataNodes, chains, allocated, freed);
		}
		finally {
			nativeProgram.endTransaction(tx, true);
		}
	}

	/**
	 * A03: a 256x byte increase must not multiply the allocation delta. What
	 * drives it is the physical DataBuffer count: one layer is a single
	 * {@code DBBuffer} chained across several 16 KiB data nodes, so the
	 * expectation comes from {@link DBBuffer#countAllocatedDataNodes()}, never
	 * from the layer count.
	 */
	@Test
	public void bufferAllocationScalesWithBuffersNotFileSize() throws Exception {
		final int smallSize = 256;
		final int largeSize = 64 * 1024;
		int tx = nativeProgram.startTransaction("allocation scaling");
		try {
			BufferMgr mgr = bufferMgr(nativeProgram);

			int allocatedBeforeSmall = mgr.getAllocatedBufferCount();
			int freeBeforeSmall = mgr.getFreeBufferCount();
			String beforeSmall = NativeWriteCounters.summary();
			create(nativeProgram, "small.bin", 0, smallSize);
			String afterSmall = NativeWriteCounters.summary();
			int allocatedAfterSmall = mgr.getAllocatedBufferCount();
			int freeAfterSmall = mgr.getFreeBufferCount();
			int smallNodes = allocatedDataNodes(nativeProgram, 0);

			int smallBuffers = (int) delta(beforeSmall, afterSmall, "fileBytesBuffers");
			int smallLayered = (int) delta(beforeSmall, afterSmall, "fileBytesLayered");
			assertEquals("small: one layered buffer per original", smallBuffers, smallLayered);
			int smallChains = smallBuffers + smallLayered;
			int smallAllocated = allocatedAfterSmall - allocatedBeforeSmall;
			int smallFreed = freeAfterSmall - freeBeforeSmall;

			int allocatedBeforeLarge = mgr.getAllocatedBufferCount();
			int freeBeforeLarge = mgr.getFreeBufferCount();
			String beforeLarge = NativeWriteCounters.summary();
			create(nativeProgram, "large.bin", 0, largeSize);
			String afterLarge = NativeWriteCounters.summary();
			int allocatedAfterLarge = mgr.getAllocatedBufferCount();
			int freeAfterLarge = mgr.getFreeBufferCount();
			int largeNodes = allocatedDataNodes(nativeProgram, 1);

			int largeBuffers = (int) delta(beforeLarge, afterLarge, "fileBytesBuffers");
			int largeLayered = (int) delta(beforeLarge, afterLarge, "fileBytesLayered");
			assertEquals("large: one layered buffer per original", largeBuffers, largeLayered);
			int largeChains = largeBuffers + largeLayered;
			int largeAllocated = allocatedAfterLarge - allocatedBeforeLarge;
			int largeFreed = freeAfterLarge - freeBeforeLarge;

			Msg.info(this, "A03 allocation scaling: small(" + smallSize + "B) allocated=" +
				smallAllocated + " free=" + smallFreed + " dataNodes=" + smallNodes +
				" chains=" + smallChains + "; large(" + largeSize + "B) allocated=" +
				largeAllocated + " free=" + largeFreed + " dataNodes=" + largeNodes +
				" chains=" + largeChains + "; byteRatio=" + (largeSize / smallSize) + "x");
			assertAllocationDelta("small", smallNodes, smallChains, smallAllocated, smallFreed);
			assertAllocationDelta("large", largeNodes, largeChains, largeAllocated, largeFreed);
			assertTrue("allocation must follow data nodes, not bytes: small=" + smallAllocated +
				" (nodes " + smallNodes + ", chains " + smallChains + "), large=" +
				largeAllocated + " (nodes " + largeNodes + ", chains " + largeChains + ")",
				largeAllocated - smallAllocated <= (largeNodes - smallNodes) +
					(largeChains - smallChains) + TABLE_BUFFER_SLACK);
		}
		finally {
			nativeProgram.endTransaction(tx, true);
		}
	}

	/**
	 * {@code refresh()} keeps the unchanged row and does not invalidate the
	 * {@code FileBytes}; its invalidate counter stays put.
	 */
	@Test
	public void refreshKeepsTheNativeRow() throws Exception {
		int tx = nativeProgram.startTransaction("refresh");
		try {
			FileBytes created = create(nativeProgram, FILENAME, 0, FILE_SIZE);
			long invalidatedBefore =
				counter(NativeWriteCounters.summary(), "fileBytesInvalidated");

			FileBytesAdapter adapter = adapter(nativeProgram);
			adapter.refresh();

			List<FileBytes> all = adapter.getAllFileBytes();
			assertEquals("the row must still be listed", 1, all.size());
			assertSame("an unchanged row keeps its instance", created, all.get(0));
			assertEquals("refresh must not invalidate an unchanged row", invalidatedBefore,
				counter(NativeWriteCounters.summary(), "fileBytesInvalidated"));
		}
		finally {
			nativeProgram.endTransaction(tx, true);
		}
	}

	/**
	 * Undo removes the row the kernel wrote, redo brings it back. T2 (#1) also
	 * pins the published root: non-negative after the create, {@code -1} after the
	 * undo (the master record's reverted root) and the same value after the redo.
	 */
	@Test
	public void undoAndRedoMoveTheKernelRow() throws Exception {
		int writtenRoot;
		int tx = nativeProgram.startTransaction("native create");
		try {
			create(nativeProgram, FILENAME, 0, FILE_SIZE);
			writtenRoot = table(nativeProgram).getRootBufferIdForNative();
			assertTrue("the kernel create must publish a root", writtenRoot >= 0);
		}
		finally {
			nativeProgram.endTransaction(tx, true);
		}
		assertEquals("the row must be committed", 1, recordCountInTransaction());

		nativeProgram.undo();
		assertEquals("undo must remove the kernel row", 0, recordCountInTransaction());
		assertEquals("undo must reset the root", -1,
			table(nativeProgram).getRootBufferIdForNative());

		nativeProgram.redo();
		assertEquals("redo must restore the kernel row", 1, recordCountInTransaction());
		assertEquals("redo must restore the persisted root", writtenRoot,
			table(nativeProgram).getRootBufferIdForNative());
	}

	/**
	 * The kernel refuses a mismatched chain pair, a negative size and a
	 * non-positive id before writing anything.
	 */
	@Test
	public void kernelRejectsMalformedDescriptors() throws Exception {
		int tx = nativeProgram.startTransaction("rejections");
		try {
			Table table = table(nativeProgram);

			assertThrows(IllegalArgumentException.class, () -> NativeA13Write.appendFileBytes(
				table, "bad", 0, 8, new int[] { 1 }, new int[] { 1, 2 }));
			assertThrows(IllegalArgumentException.class, () -> NativeA13Write.appendFileBytes(
				table, "bad", 0, -1, new int[] { 1 }, new int[] { 2 }));
			assertThrows(IllegalArgumentException.class, () -> NativeA13Write.appendFileBytes(
				table, "bad", 0, 8, new int[] { 0 }, new int[] { 2 }));
			assertThrows(IllegalArgumentException.class, () -> NativeA13Write.appendFileBytes(
				table, null, 0, 8, new int[] { 1 }, new int[] { 2 }));
			assertThrows(IllegalArgumentException.class, () -> NativeA13Write.appendFileBytes(
				table, "bad", 0, 8, null, new int[] { 2 }));

			assertEquals("a refused descriptor must not leave a row", 0,
				table.getRecordCount());
			assertEquals("a refused descriptor must not move the root", -1,
				table.getRootBufferIdForNative());
		}
		finally {
			nativeProgram.endTransaction(tx, true);
		}
	}

	/* ==================== fixtures ==================== */

	/** Create one file; the caller owns the transaction. */
	private FileBytes create(ProgramDB program, String name, long offset, long size)
			throws Exception {
		return program.getMemory()
				.createFileBytes(name, offset, size,
					new ByteArrayInputStream(Arrays.copyOf(content, (int) size)),
					TaskMonitor.DUMMY);
	}

	private int recordCountInTransaction() throws Exception {
		int tx = nativeProgram.startTransaction("read");
		try {
			return table(nativeProgram).getRecordCount();
		}
		finally {
			nativeProgram.endTransaction(tx, true);
		}
	}

	private static Table table(ProgramDB program) throws Exception {
		DBHandle handle = (DBHandle) getInstanceField("dbHandle", program.getMemory());
		return handle.getTable(FileBytesAdapterV0.TABLE_NAME);
	}

	/** The program's buffer manager; {@code DBHandle.getBufferMgr} is package private. */
	private static BufferMgr bufferMgr(ProgramDB program) throws Exception {
		DBHandle handle = (DBHandle) getInstanceField("dbHandle", program.getMemory());
		return (BufferMgr) invokeInstanceMethod("getBufferMgr", handle);
	}

	/** One NativeWriteCounters field delta across a create. */
	private static long delta(String before, String after, String key) {
		return counter(after, key) - counter(before, key);
	}

	/**
	 * A create allocates at least the physical data nodes of its chains. On top
	 * of them it may add one index node per chain (an index page holds thousands
	 * of ids, so at most one at these sizes) plus the constant row-storage
	 * buffers. Free indexes only shrink - each allocation either pops a free
	 * index or grows the index count - so the free delta is in
	 * {@code [-allocated, 0]}.
	 */
	private static void assertAllocationDelta(String label, int dataNodes, int chains,
			int allocated, int freed) {
		assertTrue(label + ": must allocate at least its data nodes, got " + allocated +
			" for " + dataNodes, allocated >= dataNodes);
		assertTrue(label + ": allocation must stay O(buffers), got " + allocated + " for " +
			dataNodes + " data nodes and " + chains + " chains",
			allocated <= dataNodes + chains + TABLE_BUFFER_SLACK);
		assertTrue(label + ": allocating can not grow the free list, got " + freed,
			freed <= 0);
		assertTrue(label + ": free delta can not exceed the allocations, got " + freed +
			" for " + allocated, freed >= -allocated);
	}

	/**
	 * Physical data nodes actually allocated for the row's original and layered
	 * chains. {@code FileBytesAdapterV0} stores one {@code DBBuffer} per layer,
	 * but a {@code DBBuffer} chains several data nodes, so a 64 KiB layer spans
	 * several nodes, not one.
	 */
	private static int allocatedDataNodes(ProgramDB program, long key) throws Exception {
		DBRecord record = row(program, key);
		DBHandle handle = (DBHandle) getInstanceField("dbHandle", program.getMemory());
		int nodes = 0;
		for (int column : new int[] { FileBytesAdapter.BUF_IDS_COL,
			FileBytesAdapter.LAYERED_BUF_IDS_COL }) {
			BinaryField field = (BinaryField) record.getFieldValue(column);
			for (int id : new BinaryCodedField(field).getIntArray()) {
				nodes += handle.getBuffer(id).countAllocatedDataNodes();
			}
		}
		return nodes;
	}

	private static DBRecord row(ProgramDB program, long key) throws Exception {
		DBRecord record = table(program).getRecord(key);
		assertNotNull("row " + key + " must exist", record);
		return record;
	}

	private static FileBytesAdapter adapter(ProgramDB program) throws Exception {
		return (FileBytesAdapter) getInstanceField("fileBytesAdapter", program.getMemory());
	}

	/** The exact {@code DBRecord.write} bytes the row stores. */
	private static byte[] rowBody(DBRecord record) throws Exception {
		// Anonymous subclass: the sized constructor is protected.
		DataBuffer buffer = new DataBuffer(record.length()) {
		};
		record.write(buffer, 0);
		return buffer.get(0, record.length());
	}

	private static byte[] originalBytes(FileBytes file) throws Exception {
		byte[] bytes = new byte[(int) file.getSize()];
		assertEquals("original byte count", bytes.length, file.getOriginalBytes(0, bytes));
		return bytes;
	}

	private static long counter(String summary, String key) {
		for (String part : summary.split(" ")) {
			int equals = part.indexOf('=');
			if (equals > 0 && part.substring(0, equals).equals(key)) {
				return Long.parseLong(part.substring(equals + 1));
			}
		}
		throw new AssertionError("no " + key + " in " + summary);
	}
}
