/* ###
 * IP: GHIDRA
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */
package ghidra.program.database.map;

import static org.junit.Assert.*;
import static org.junit.Assume.assumeTrue;

import java.io.IOException;
import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.List;

import org.junit.*;

import db.*;
import generic.test.AbstractGenericTest;
import ghidra.program.model.address.*;
import ghidra.util.exception.VersionException;

/**
 * LS-4 A13 (DA179) W1: {@code AddressMapDBAdapterV1.setEntries} /
 * {@code addBaseAddress} write their three columns through the kernel when
 * {@code ghidra.db.nativeA13Write.enabled} is on, and byte-for-byte through the
 * Java {@code DBRecord} path when it is off.
 * <p>
 * The differential is row-level: both fixtures use the production adapter on a
 * DBHandle whose {@code ADDRESS MAP} table has the V1 schema, and the captured
 * rows are compared by key and by the three decoded columns. With
 * {@code -I docs/programdb/tools/native-table.init.gradle} the "on" fixture is
 * served by the native table layer; without it the test skips the kernel side
 * instead of calling the Java fallback a kernel result.
 * <p>
 * Covered here: dense {@code setEntries}, explicit-key {@code addBaseAddress},
 * non-empty-table refusal, duplicate-key refusal, over-long name, null name,
 * and A12 undo/redo plus a fresh native open at the persisted master root.
 * The kernel-only {@code deleted = 2} refusal and the batch rollback are pinned
 * by the Rust tests ({@code ls4_a13_addr_*}); a Java {@code boolean} cannot
 * express {@code 2}, and the Java precheck rejects a non-empty table before the
 * kernel is reached. No event is produced on either path.
 */
public class AddressMapA13WriteTest extends AbstractGenericTest {

	private static final int BUFFER_SIZE = 4096;
	private static final int CACHE_SIZE = 4 * 1024 * 1024;
	private static final int NAME_COL = 0;
	private static final int SEGMENT_COL = 1;
	private static final int DELETED_COL = 2;

	private static final String A13_SWITCH = "ghidra.db.nativeA13Write.enabled";
	private static final String DEVICE_NAME = "ram";

	@BeforeClass
	public static void loadKernel() {
		assumeTrue("native memory kernel is not available", NativeMemoryView.tryLoad() != null);
		String ambient = System.getProperty(A13_SWITCH);
		try {
			System.setProperty(A13_SWITCH, "true");
			NativeA13Write.get();
		}
		catch (UnsupportedOperationException e) {
			Assume.assumeNoException("native A13 write kernel is not available", e);
		}
		finally {
			restore(A13_SWITCH, ambient);
		}
	}

	@Test
	public void appendRowsMatchTheJavaPath() throws Exception {
		List<String> javaRows;
		try (Fixture fixture = new Fixture(false)) {
			appendThree(fixture);
			javaRows = rowsOf(fixture);
		}

		List<String> nativeRows;
		try (Fixture fixture = new Fixture(true)) {
			assumeNativeTable(fixture);
			appendThree(fixture);
			nativeRows = rowsOf(fixture);
			assertTrue("the kernel must publish a root for the appended rows",
				fixture.table.getRootBufferIdForNative() >= 0);
		}

		assertEquals("addBaseAddress rows must be identical either way", javaRows, nativeRows);
		assertEquals(3, nativeRows.size());
		assertEquals(List.of(
			"0|ram|0|false",
			"1|ram|1|false",
			"2|ov_1|32|false"), nativeRows);
	}

	@Test
	public void setEntriesRowsMatchTheJavaPath() throws Exception {
		List<String> javaRows;
		try (Fixture fixture = new Fixture(false)) {
			fixture.adapter.setEntries(entries());
			javaRows = rowsOf(fixture);
		}

		List<String> nativeRows;
		try (Fixture fixture = new Fixture(true)) {
			assumeNativeTable(fixture);
			fixture.adapter.setEntries(entries());
			nativeRows = rowsOf(fixture);
			assertTrue("the kernel must publish a root for the dense batch",
				fixture.table.getRootBufferIdForNative() >= 0);
		}

		assertEquals("setEntries rows must be identical either way", javaRows, nativeRows);
		assertEquals(List.of(
			"0|ram|0|false",
			"1|ov_1|2|false",
			"2|Deleted_ov_2|0|true"), nativeRows);
	}

	/**
	 * A12 undo/redo: rows the kernel writes through {@code setEntries} must
	 * disappear on undo, come back on redo, and still be there after the native
	 * storage re-opens at the root the master record now names. The last step is
	 * the root-persistence check: a write that ignores its {@code out_root} would
	 * leave the master pointing at the pre-write root, so redo/reopen reads empty.
	 * <p>
	 * T2 (#1): the table's root buffer id is asserted at each step - published by
	 * the write, back to {@code -1} on undo, and the same value again on redo.
	 */
	@Test
	public void setEntriesUndoRedoSurvivesReload() throws Exception {
		try (Fixture fixture = new Fixture(true)) {
			assumeNativeTable(fixture);
			fixture.adapter.setEntries(entries());
			assertEquals("the rows must be written", 3, fixture.table.getRecordCount());
			int writtenRoot = fixture.table.getRootBufferIdForNative();
			assertTrue("the kernel write must publish a root", writtenRoot >= 0);
			fixture.commit();

			assertTrue("undo must remove the kernel-written rows", fixture.handle.undo());
			assertEquals("the record count must return to the pre-write value", 0,
				fixture.table.getRecordCount());
			assertEquals("undo must reset the root", -1,
				fixture.table.getRootBufferIdForNative());
			assertTrue(rowsOf(fixture).isEmpty());

			assertTrue("redo must restore the kernel-written rows", fixture.handle.redo());
			assertEquals(3, fixture.table.getRecordCount());
			assertEquals("redo must restore the persisted root", writtenRoot,
				fixture.table.getRootBufferIdForNative());
			assertEquals(setEntriesRows(), rowsOf(fixture));

			fixture.reloadNativeStorage();
			assertEquals("a fresh open at the persisted root must still see the rows", 3,
				fixture.table.getRecordCount());
			assertEquals(writtenRoot, fixture.table.getRootBufferIdForNative());
			assertEquals(setEntriesRows(), rowsOf(fixture));
		}
	}

	/**
	 * A12 undo/redo for the {@code addBaseAddress} path: the appended rows are
	 * undone and redone as one checkpoint, and a fresh native open still finds
	 * them at the persisted root.
	 */
	@Test
	public void addBaseAddressUndoRedoSurvivesReload() throws Exception {
		try (Fixture fixture = new Fixture(true)) {
			assumeNativeTable(fixture);
			appendThree(fixture);
			assertEquals("the rows must be written", 3, fixture.table.getRecordCount());
			int writtenRoot = fixture.table.getRootBufferIdForNative();
			assertTrue("the kernel append must publish a root", writtenRoot >= 0);
			fixture.commit();

			assertTrue("undo must remove the kernel-appended rows", fixture.handle.undo());
			assertEquals("the record count must return to the pre-write value", 0,
				fixture.table.getRecordCount());
			assertEquals("undo must reset the root", -1,
				fixture.table.getRootBufferIdForNative());
			assertTrue(rowsOf(fixture).isEmpty());

			assertTrue("redo must restore the kernel-appended rows", fixture.handle.redo());
			assertEquals(3, fixture.table.getRecordCount());
			assertEquals("redo must restore the persisted root", writtenRoot,
				fixture.table.getRootBufferIdForNative());
			assertEquals(appendRows(), rowsOf(fixture));

			fixture.reloadNativeStorage();
			assertEquals("a fresh open at the persisted root must still see the rows", 3,
				fixture.table.getRecordCount());
			assertEquals(writtenRoot, fixture.table.getRootBufferIdForNative());
			assertEquals(appendRows(), rowsOf(fixture));
		}
	}

	@Test
	public void kernelRefusalsMapToTheJavaExceptions() throws Exception {
		try (Fixture fixture = new Fixture(true)) {
			assumeNativeTable(fixture);
			fixture.adapter.setEntries(entries());
			int writtenRoot = fixture.table.getRootBufferIdForNative();

			// The adapter's own precondition (same as the Java path).
			assertThrows(IllegalStateException.class, () -> fixture.adapter.setEntries(entries()));

			// The kernel's non-empty-table rule (-13), reached through the binding.
			IllegalStateException notEmpty = assertThrows(IllegalStateException.class,
				() -> NativeA13Write.get()
						.putEntries(fixture.table, new String[] { "ram" }, new int[] { 0 },
							new boolean[] { false }));
			assertTrue("the non-empty refusal must carry -13: " + notEmpty.getMessage(),
				notEmpty.getMessage().contains("-13"));

			// addBaseAddress key = addresses.length, so this key exists (-12).
			IllegalStateException duplicate = assertThrows(IllegalStateException.class,
				() -> NativeA13Write.get().appendEntry(fixture.table, 0, "ram", 0, false));
			assertTrue("the duplicate refusal must carry -12: " + duplicate.getMessage(),
				duplicate.getMessage().contains("-12"));

			// A negative key is the kernel's -15, mapped to IllegalArgumentException.
			IllegalArgumentException invalidKey = assertThrows(IllegalArgumentException.class,
				() -> NativeA13Write.get().appendEntry(fixture.table, -1, "ram", 0, false));
			assertTrue("the invalid-key refusal must carry -15: " + invalidKey.getMessage(),
				invalidKey.getMessage().contains("-15"));

			String overLong = "a".repeat(65536);
			assertThrows(IllegalArgumentException.class,
				() -> NativeA13Write.get()
						.putEntries(fixture.table, new String[] { overLong }, new int[] { 0 },
							new boolean[] { false }));
			assertThrows(IllegalArgumentException.class,
				() -> NativeA13Write.get()
						.putEntries(fixture.table, new String[] { null }, new int[] { 0 },
							new boolean[] { false }));

			assertEquals("a refused call leaves the three rows in place", 3,
				fixture.table.getRecordCount());
			assertEquals("a refused call must not move the root", writtenRoot,
				fixture.table.getRootBufferIdForNative());
		}
	}

	private static void appendThree(Fixture fixture) throws IOException {
		AddressSpace overlay = new GenericAddressSpace("ov_1", 64, AddressSpace.TYPE_RAM, 1);
		fixture.adapter.addBaseAddress(fixture.space.getAddress(0), 0);
		fixture.adapter.addBaseAddress(fixture.space.getAddress(0x1_0000), 0x1_0000_0000L);
		fixture.adapter.addBaseAddress(overlay.getAddress(0), 0x20_0000_0000L);
	}

	private static List<AddressMapDBAdapter.AddressMapEntry> entries() {
		return List.of(new AddressMapDBAdapter.AddressMapEntry(0, "ram", 0, false),
			new AddressMapDBAdapter.AddressMapEntry(1, "ov_1", 2, false),
			new AddressMapDBAdapter.AddressMapEntry(2, "Deleted_ov_2", 0, true));
	}

	private static List<String> setEntriesRows() {
		return List.of("0|ram|0|false", "1|ov_1|2|false", "2|Deleted_ov_2|0|true");
	}

	private static List<String> appendRows() {
		return List.of("0|ram|0|false", "1|ram|1|false", "2|ov_1|32|false");
	}

	private static List<String> rowsOf(Fixture fixture) throws IOException {
		List<String> rows = new ArrayList<>();
		RecordIterator it = fixture.table.iterator();
		while (it.hasNext()) {
			DBRecord rec = it.next();
			rows.add(rec.getKey() + "|" + rec.getString(NAME_COL) + "|" +
				rec.getIntValue(SEGMENT_COL) + "|" + rec.getBooleanValue(DELETED_COL));
		}
		return rows;
	}

	private static void assumeNativeTable(Fixture fixture) throws Exception {
		assumeTrue("the native table layer is not active - run with " +
			"-I docs/programdb/tools/native-table.init.gradle",
			fixture.nativeProjectionHandle() != 0);
	}

	private static void restore(String property, String ambient) {
		if (ambient == null) {
			System.clearProperty(property);
		}
		else {
			System.setProperty(property, ambient);
		}
	}

	/** One adapter over a fresh in-memory DB, built with the switch in a known state. */
	private static final class Fixture implements AutoCloseable {
		final DBHandle handle;
		final long transaction;
		final Table table;
		final AddressSpace space;
		final AddressMapDBAdapter adapter;

		Fixture(boolean nativeWriteOn)
				throws IOException, VersionException {
			System.setProperty(A13_SWITCH, Boolean.toString(nativeWriteOn));
			handle = new DBHandle(BUFFER_SIZE, CACHE_SIZE);
			// Create the table in its own checkpoint: undo must revert the rows,
			// not the table itself.
			long setup = handle.startTransaction();
			AddressSpace ram = new GenericAddressSpace(DEVICE_NAME, 64, AddressSpace.TYPE_RAM, 0);
			AddressFactory factory = new DefaultAddressFactory(new AddressSpace[] { ram });
			space = factory.getDefaultAddressSpace();
			adapter = new AddressMapDBAdapterV1(handle, factory, true);
			table = handle.getTable(AddressMapDBAdapter.TABLE_NAME);
			handle.endTransaction(setup, true);
			transaction = handle.startTransaction();
		}

		/** Commit the write checkpoint so the test can undo it. */
		void commit() throws IOException {
			if (handle.isTransactionActive()) {
				handle.endTransaction(transaction, true);
			}
		}

		/**
		 * Close the native storage so the next read re-opens at
		 * {@code rootBufferId}, the root the master record persisted.
		 */
		void reloadNativeStorage() throws Exception {
			Method method = Table.class.getDeclaredMethod("resetNativeStorage");
			method.setAccessible(true);
			method.invoke(table);
		}

		long nativeProjectionHandle() throws Exception {
			Method method = Table.class.getDeclaredMethod("nativeProjectionHandle");
			method.setAccessible(true);
			return (Long) method.invoke(table);
		}

		@Override
		public void close() throws IOException {
			commit();
			handle.close();
		}
	}
}
