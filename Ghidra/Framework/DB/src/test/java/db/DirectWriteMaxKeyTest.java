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
package db;

import static org.junit.Assert.*;

import java.io.File;
import java.io.IOException;

import org.junit.After;
import org.junit.Assume;
import org.junit.Before;
import org.junit.Test;

import db.buffers.BufferFile;
import db.buffers.BufferFileManager;
import db.buffers.LocalManagedBufferFile;
import generic.test.AbstractGenericTest;
import utilities.util.FileUtilities;
import ghidra.util.exception.CancelledException;

/**
 * G1 direct-write seam (D015/D016/D017/D020): a row the kernel writes raises and
 * persists the table's high-water mark (master-record column 7), while the Java
 * {@code TableRecord} mirror is only raised by {@code putRecord}. Before this
 * unit the mark stayed behind, the next {@code MasterTable.flush()} wrote the
 * stale value back, and a reopen handed out a key an existing row already owned
 * (the kernel put is insert-or-replace, so the row was silently replaced).
 * <p>
 * The tests drive the real A13 exports ({@code gn_fb_append_row},
 * {@code gn_addr_map_put_entries}, {@code gn_addr_map_append_entry}) against a
 * native {@link DBHandle} and assert the two invariants the fix establishes:
 * <ol>
 * <li>after the write and after the commit (the flush), the mirror, the master
 * column and the kernel's {@code gn_table_key_state} mark all agree;</li>
 * <li>after a save and reopen the next create takes {@code mark + 1} and the
 * table holds two rows, not one replaced row.</li>
 * </ol>
 * Skipped when the native table layer or the A13 kernel is unavailable
 * ({@code -I docs/programdb/tools/native-table.init.gradle} plus
 * {@code -Dghidra.db.nativeA13Write.enabled=true}).
 */
public class DirectWriteMaxKeyTest extends AbstractGenericTest {

	private static final String TABLE_SWITCH = "ghidra.db.nativeTable.enabled";
	private static final String BUFFERMGR_SWITCH = "ghidra.db.nativeBufferMgr.enabled";
	private static final String MANAGED_SWITCH = "ghidra.db.nativeManaged.enabled";
	private static final String A13_SWITCH = "ghidra.db.nativeA13Write.enabled";

	private static final int NAME_COL = 0;

	private static final String FILE_BYTES_TABLE = "File Bytes";
	private static final Schema FILE_BYTES_SCHEMA = new Schema(0, LongField.INSTANCE, "Key",
		new Field[] { StringField.INSTANCE, LongField.INSTANCE, LongField.INSTANCE,
			BinaryField.INSTANCE, BinaryField.INSTANCE },
		new String[] { "Filename", "Offset", "Size", "Chain Buffer IDs",
			"Layered Chain Buffer IDs" },
		null);

	private static final String ADDRESS_MAP_TABLE = "ADDRESS MAP";
	private static final Schema ADDRESS_MAP_SCHEMA = new Schema(0, LongField.INSTANCE, "Key",
		new Field[] { StringField.INSTANCE, IntField.INSTANCE, BooleanField.INSTANCE },
		new String[] { "Space Name", "Segment", "Deleted" }, null);

	private File testDir;
	private DBHandle dbh;
	private BufferFileManager fileMgr;
	private BufferFile bfile;

	private String savedTableSwitch;
	private String savedBufferMgrSwitch;
	private String savedManagedSwitch;
	private String savedA13Switch;

	@Before
	public void setUp() throws Exception {
		savedTableSwitch = System.getProperty(TABLE_SWITCH);
		savedBufferMgrSwitch = System.getProperty(BUFFERMGR_SWITCH);
		savedManagedSwitch = System.getProperty(MANAGED_SWITCH);
		savedA13Switch = System.getProperty(A13_SWITCH);
		System.setProperty(TABLE_SWITCH, "true");
		System.setProperty(BUFFERMGR_SWITCH, "true");
		System.setProperty(MANAGED_SWITCH, "true");
		System.setProperty(A13_SWITCH, "true");

		testDir = createTempDirectory(getClass().getSimpleName());
		dbh = new DBHandle(256, 4 * 1024 * 1024);
		if (dbh.getBufferMgr() == null || dbh.getBufferMgr().getNativeHandle() == 0) {
			Assume.assumeTrue(
				"native BufferMgr unavailable (switch off, DLL or build-id missing)", false);
		}
		Assume.assumeTrue("native A13 write kernel is not available",
			NativeA13Write.isAvailable());
	}

	@After
	public void tearDown() throws Exception {
		restore(TABLE_SWITCH, savedTableSwitch);
		restore(BUFFERMGR_SWITCH, savedBufferMgrSwitch);
		restore(MANAGED_SWITCH, savedManagedSwitch);
		restore(A13_SWITCH, savedA13Switch);
		if (dbh != null) {
			dbh.close();
			dbh = null;
		}
		if (bfile != null) {
			bfile.close();
			bfile = null;
		}
		fileMgr = null;
		FileUtilities.deleteDir(testDir);
	}

	/**
	 * D016 + D015 + D020: a {@code File Bytes} create raises the mirror at once,
	 * the commit's flush leaves column 7 at the kernel's mark, and the reopened
	 * table appends instead of replacing.
	 */
	@Test
	public void testFileBytesCreateKeepsThePersistedMarkAcrossAFlushAndReopen()
			throws Exception {
		Table table = createTable(FILE_BYTES_TABLE, FILE_BYTES_SCHEMA);

		long key;
		long txId = dbh.startTransaction();
		try {
			key = NativeA13Write.appendFileBytes(table, "a.bin", 0, 16, new int[] { 3 },
				new int[] { 4 });
			// D016/D020: the mirror follows the kernel immediately, not at the save.
			assertEquals("the create's key must be adopted", key, table.getMaxKey());
			assertEquals("the mirror must equal the kernel mark", key, kernelMaxKey(table));
		}
		finally {
			dbh.endTransaction(txId, true);
		}

		// D015: MasterTable.flush() ran inside endTransaction; it must not have
		// written a stale column 7.
		assertEquals("the flush must persist the kernel's mark", kernelMaxKey(table),
			masterMaxKey(table));
		assertEquals("the mirror and the persisted mark must agree", masterMaxKey(table),
			table.getMaxKey());

		saveAndReopen();
		Table reloaded = dbh.getTable(FILE_BYTES_TABLE);
		assertNotNull(reloaded);
		assertEquals("the reopened mark must be the kernel's", key, reloaded.getMaxKey());
		assertEquals("the next key continues above the row", key + 1, reloaded.getKey());

		long second;
		long txId2 = dbh.startTransaction();
		try {
			second = NativeA13Write.appendFileBytes(reloaded, "b.bin", 16, 16, new int[] { 5 },
				new int[] { 6 });
		}
		finally {
			dbh.endTransaction(txId2, true);
		}
		assertEquals("the second create takes the next key", key + 1, second);
		assertEquals("the second create must append, not replace", 2,
			reloaded.getRecordCount());
		DBRecord secondRow = reloaded.getRecord(second);
		assertNotNull("the second row must exist", secondRow);
		assertEquals("b.bin", secondRow.getString(NAME_COL));
		DBRecord firstRow = reloaded.getRecord(key);
		assertNotNull("the first row must survive", firstRow);
		assertEquals("a.bin", firstRow.getString(NAME_COL));
	}

	/**
	 * D017 + D020: the dense {@code setEntries} batch and the explicit
	 * {@code addBaseAddress} append both leave the mirror at the last key the
	 * kernel wrote, so the flush persists the same mark the kernel did.
	 */
	@Test
	public void testAddressMapBatchAndAppendAdoptTheirKeys() throws Exception {
		Table table = createTable(ADDRESS_MAP_TABLE, ADDRESS_MAP_SCHEMA);

		long txId = dbh.startTransaction();
		try {
			NativeA13Write.get().putEntries(table, new String[] { "ram", "ov_1" },
				new int[] { 0, 2 }, new boolean[] { false, false });
			assertEquals("the dense batch's last key must be adopted", 1, table.getMaxKey());
			assertEquals("the mirror must equal the kernel mark", 1, kernelMaxKey(table));

			long appended = NativeA13Write.get().appendEntry(table, 2, "ov_2", 0, false);
			assertEquals(2, appended);
			assertEquals("the append's key must be adopted", 2, table.getMaxKey());
			assertEquals(2, kernelMaxKey(table));
		}
		finally {
			dbh.endTransaction(txId, true);
		}

		assertEquals("the flush must persist the kernel's mark", 2, masterMaxKey(table));
		assertEquals(2, kernelMaxKey(table));

		saveAndReopen();
		Table reloaded = dbh.getTable(ADDRESS_MAP_TABLE);
		assertNotNull(reloaded);
		assertEquals("the reopened mark must be the kernel's", 2, reloaded.getMaxKey());
		assertEquals("the next key continues above the rows", 3, reloaded.getKey());
		assertEquals("three rows, none replaced", 3, reloaded.getRecordCount());
		DBRecord appendedRow = reloaded.getRecord(2);
		assertNotNull("the appended row must exist", appendedRow);
		assertEquals("ov_2", appendedRow.getString(NAME_COL));
	}

	/* ==================== fixtures ==================== */

	private Table createTable(String name, Schema schema) throws IOException {
		long txId = dbh.startTransaction();
		try {
			return dbh.createTable(name, schema);
		}
		finally {
			dbh.endTransaction(txId, true);
		}
	}

	/** The kernel's persisted mark for {@code table} (master column 7). */
	private long kernelMaxKey(Table table) throws IOException {
		TableStorage storage = table.getStorageForTest();
		assertTrue("native table backend expected, got " + storage,
			storage instanceof NativeTableStorage);
		return ((NativeTableStorage) storage).keyState()[0];
	}

	/** The master-record mirror of {@code table} (column 7), the flush's source. */
	private long masterMaxKey(Table table) {
		long tableNum = table.getTableNum();
		for (TableRecord tableRecord : dbh.getMasterTable().getTableRecords()) {
			if (tableRecord.getTableNum() == tableNum) {
				return tableRecord.getMaxKey();
			}
		}
		fail("master record for table " + tableNum + " not found");
		return Long.MIN_VALUE;
	}

	private void saveAndReopen() throws IOException, CancelledException {
		BufferFileManager mgr = DBTestUtils.getBufferFileManager(testDir, "db");
		BufferFile bf = new LocalManagedBufferFile(dbh.getBufferSize(), mgr, -1);
		try {
			dbh.saveAs(bf, true, null);
		}
		catch (CancelledException e) {
			fail("saveAs cancelled: " + e.getMessage());
		}
		dbh.close();
		fileMgr = mgr;
		bfile = new LocalManagedBufferFile(fileMgr, true, -1, -1);
		dbh = new DBHandle(bfile);
	}

	private static void restore(String property, String value) {
		if (value == null) {
			System.clearProperty(property);
		}
		else {
			System.setProperty(property, value);
		}
	}
}
