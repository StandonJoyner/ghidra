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
package db;

import static org.junit.Assert.*;

import java.io.File;
import java.io.IOException;
import java.util.ArrayList;
import java.util.HexFormat;
import java.util.List;

import org.junit.After;
import org.junit.Assume;
import org.junit.Before;
import org.junit.Test;

import db.buffers.LocalBufferFile;
import generic.test.AbstractGenericTest;
import ghidra.util.task.TaskMonitor;
import utilities.util.FileUtilities;

/**
 * LS-5c M2: {@link Table#putRecordNativeFieldKey(DBRecord)} owns the byte-key
 * ({@code Calling Conventions}) kernel row write.
 * <p>
 * The seam is the B1 ruling: encode with {@link DBRecordCodec}, put through
 * {@link NativeFieldKeyTable}, mirror the published root and the record count
 * into the table; the adapter decides when to take it. These tests pin the four
 * M2 obligations against a real native {@link DBHandle}:
 * <ol>
 * <li>a native put publishes a root, keeps {@link Table#getRecordCount()}
 * authoritative and is visible to the Java iterator;</li>
 * <li>after the signature switch is turned off, native rows stay readable and
 * Java writes them further with no loss across a save/reopen;</li>
 * <li>a refused kernel write leaves zero side effects (count, root, rows);</li>
 * <li>the long-key signature tables ignore the signature switch (A2: their path
 * belongs to the global native-table switches) and their kernel row writes are
 * counted (D1).</li>
 * </ol>
 * Native-only: without the test DLL and a native buffer manager the suite is
 * skipped, exactly like {@link NativeTableRecordCountTest}.
 */
public class NativeFieldKeyRowWiringTest extends AbstractGenericTest {

	private static final String TABLE_SWITCH = "ghidra.db.nativeTable.enabled";
	private static final String BUFFERMGR_SWITCH = "ghidra.db.nativeBufferMgr.enabled";
	private static final String MANAGED_SWITCH = "ghidra.db.nativeManaged.enabled";
	/** Package-private in SoftwareModeling; this package can not import it. */
	private static final String SIGNATURE_SWITCH =
		"ghidra.db.nativeDataTypeSignatureRowCodec.enabled";

	private static final Schema CC_SCHEMA = new Schema(0, ByteField.INSTANCE, "ID",
		new Field[] { StringField.INSTANCE }, new String[] { "Name" });

	private static final Schema FD_SCHEMA = new Schema(2, LongField.INSTANCE, "Data Type ID",
		new Field[] { StringField.INSTANCE, StringField.INSTANCE, LongField.INSTANCE,
			LongField.INSTANCE, ByteField.INSTANCE, ByteField.INSTANCE, LongField.INSTANCE,
			LongField.INSTANCE, LongField.INSTANCE, LongField.INSTANCE },
		new String[] { "Name", "Comment", "Category ID", "Return Type ID", "Flags",
			"Call Conv ID", "Source Archive ID", "Source Data Type ID", "Source Sync Time",
			"Last Change Time" });

	private static final Schema FP_SCHEMA = new Schema(1, LongField.INSTANCE, "Parameter ID",
		new Field[] { LongField.INSTANCE, LongField.INSTANCE, StringField.INSTANCE,
			StringField.INSTANCE, IntField.INSTANCE, IntField.INSTANCE },
		new String[] { "Parent ID", "Data Type ID", "Name", "Comment", "Ordinal",
			"Data Type Length" });

	private static final String CC_TABLE = "Calling Conventions";
	private static final String FD_TABLE = "Function Definitions";
	private static final String FP_TABLE = "Function Parameters";

	private String savedSignatureSwitch;
	private String savedTableSwitch;
	private String savedBufferMgrSwitch;
	private String savedManagedSwitch;
	private File testDir;

	@Before
	public void setUp() throws Exception {
		savedSignatureSwitch = System.getProperty(SIGNATURE_SWITCH);
		savedTableSwitch = System.getProperty(TABLE_SWITCH);
		savedBufferMgrSwitch = System.getProperty(BUFFERMGR_SWITCH);
		savedManagedSwitch = System.getProperty(MANAGED_SWITCH);
		System.setProperty(SIGNATURE_SWITCH, "true");
		System.setProperty(TABLE_SWITCH, "true");
		System.setProperty(BUFFERMGR_SWITCH, "true");
		System.setProperty(MANAGED_SWITCH, "true");
		testDir = createTempDirectory(getClass().getSimpleName());
	}

	@After
	public void tearDown() throws Exception {
		restore(SIGNATURE_SWITCH, savedSignatureSwitch);
		restore(TABLE_SWITCH, savedTableSwitch);
		restore(BUFFERMGR_SWITCH, savedBufferMgrSwitch);
		restore(MANAGED_SWITCH, savedManagedSwitch);
		if (testDir != null) {
			FileUtilities.deleteDir(testDir);
			testDir = null;
		}
	}

	private static void restore(String property, String value) {
		if (value == null) {
			System.clearProperty(property);
		}
		else {
			System.setProperty(property, value);
		}
	}

	private DBHandle openNativeDb() throws IOException {
		DBHandle db = new DBHandle(256, 4 * 1024 * 1024);
		if (db.getBufferMgr() == null || db.getBufferMgr().getNativeHandle() == 0) {
			db.close();
			Assume.assumeTrue(
				"native BufferMgr unavailable (switch off, DLL or build-id missing)", false);
		}
		return db;
	}

	private static Table createTable(DBHandle db, String name, Schema schema) throws IOException {
		long tx = db.startTransaction();
		try {
			return db.createTable(name, schema);
		}
		finally {
			db.endTransaction(tx, true);
		}
	}

	private static DBRecord ccRecord(byte key, String name) {
		DBRecord record = CC_SCHEMA.createRecord(new ByteField(key));
		record.setString(0, name);
		return record;
	}

	private static void putNative(DBHandle db, Table table, DBRecord record) throws IOException {
		long tx = db.startTransaction();
		try {
			assertTrue("kernel field-key write must be accepted",
				table.putRecordNativeFieldKey(record));
		}
		finally {
			db.endTransaction(tx, true);
		}
	}

	private static String nameOf(Table table, byte key) throws IOException {
		DBRecord record = table.getRecord(new ByteField(key));
		if (record == null) {
			return null;
		}
		return record.getString(0);
	}

	/* ==================== 1. root, count, visibility ==================== */

	@Test
	public void nativePutPublishesRootCountAndRows() throws Exception {
		DBHandle db = openNativeDb();
		try {
			Table table = createTable(db, CC_TABLE, CC_SCHEMA);
			putNative(db, table, ccRecord((byte) 0xff, "cdecl"));
			putNative(db, table, ccRecord((byte) 0x02, "stdcall"));
			putNative(db, table, ccRecord((byte) 0x03, "fastcall"));

			assertTrue("the native put must publish a root",
				table.getRootBufferIdForNative() > 0);
			assertEquals("Table.getRecordCount must be authoritative", 3,
				table.getRecordCount());
			assertEquals("activity proof (D1): one kernel row write per put", 3,
				table.nativeFieldKeyWriterPutsForTest());
			assertEquals(List.of("ff", "02", "03"), keyHexes(table));
			assertEquals("cdecl", nameOf(table, (byte) 0xff));
			assertEquals("stdcall", nameOf(table, (byte) 0x02));
			assertEquals("fastcall", nameOf(table, (byte) 0x03));

			// Same payload through the Java leg: byte-key rows must be identical.
			Table javaTable = createTable(db, CC_TABLE + " (java)", CC_SCHEMA);
			long tx = db.startTransaction();
			try {
				javaTable.putRecord(ccRecord((byte) 0xff, "cdecl"));
				javaTable.putRecord(ccRecord((byte) 0x02, "stdcall"));
				javaTable.putRecord(ccRecord((byte) 0x03, "fastcall"));
			}
			finally {
				db.endTransaction(tx, true);
			}
			assertEquals("on/off row equivalence", rawRows(javaTable), rawRows(table));
			assertEquals("both legs report the same count",
				javaTable.getRecordCount(), table.getRecordCount());
		}
		finally {
			db.close();
		}
	}

	/* ==================== 2. switch-off rollback ==================== */

	@Test
	public void switchOffKeepsNativeRowsAndJavaContinues() throws Exception {
		File first = new File(testDir, "cc-native.db");
		DBHandle db = openNativeDb();
		try {
			Table table = createTable(db, CC_TABLE, CC_SCHEMA);
			putNative(db, table, ccRecord((byte) 0xff, "cdecl"));
			putNative(db, table, ccRecord((byte) 0x02, "stdcall"));
			db.saveAs(first, true, TaskMonitor.DUMMY);
		}
		finally {
			db.close();
		}

		// Switch off: the kernel writer must not be used, but the rows the kernel
		// wrote must still be readable and writable through the Java B+ tree.
		System.setProperty(SIGNATURE_SWITCH, "false");
		File second = new File(testDir, "cc-java.db");
		LocalBufferFile file = new LocalBufferFile(first, false);
		DBHandle reopened = new DBHandle(file);
		try {
			Table table = reopened.getTable(CC_TABLE);
			assertNotNull("Calling Conventions must survive the reopen", table);
			assertEquals("native rows must survive the reopen", 2, table.getRecordCount());
			assertEquals("cdecl", nameOf(table, (byte) 0xff));
			assertEquals("stdcall", nameOf(table, (byte) 0x02));
			assertEquals("a non-long-key table never selects NativeTableStorage", 0L,
				table.nativeProjectionHandle());

			long tx = reopened.startTransaction();
			try {
				table.putRecord(ccRecord((byte) 0x03, "fastcall"));
			}
			finally {
				reopened.endTransaction(tx, true);
			}

			assertEquals("the Java write must extend the native tree", 3,
				table.getRecordCount());
			assertEquals("switch off must not touch the kernel writer", 0L,
				table.nativeFieldKeyWriterPutsForTest());
			assertEquals("fastcall", nameOf(table, (byte) 0x03));
			reopened.saveAs(second, true, TaskMonitor.DUMMY);
		}
		finally {
			reopened.close();
			file.close();
		}

		LocalBufferFile reopenedFile = new LocalBufferFile(second, true);
		DBHandle finalHandle = new DBHandle(reopenedFile);
		try {
			Table table = finalHandle.getTable(CC_TABLE);
			assertNotNull(table);
			assertEquals("no row may be lost across the rollback", 3, table.getRecordCount());
			assertEquals(List.of("ff", "02", "03"), keyHexes(table));
		}
		finally {
			finalHandle.close();
			reopenedFile.close();
		}
	}

	/* ==================== 3. refused write: zero side effects ==================== */

	@Test
	public void refusedWriteLeavesNoSideEffects() throws Exception {
		DBHandle db = openNativeDb();
		try {
			Table table = createTable(db, CC_TABLE, CC_SCHEMA);
			StringBuilder huge = new StringBuilder();
			for (int i = 0; i < 4000; i++) {
				huge.append('x');
			}
			DBRecord record = ccRecord((byte) 0x02, huge.toString());

			long tx = db.startTransaction();
			try {
				assertThrows("the M1 variable-record limit must refuse the body",
					IOException.class, () -> table.putRecordNativeFieldKey(record));
				assertEquals("a refused write must not change the count", 0,
					table.getRecordCount());
				assertEquals("a refused write must not count as a kernel row write", 0,
					table.nativeFieldKeyWriterPutsForTest());
				assertTrue("a refused write must not publish a root",
					table.getRootBufferIdForNative() < 0);
				assertFalse("a refused write must not leave a row", table.iterator().hasNext());
			}
			finally {
				db.endTransaction(tx, false);
			}
		}
		finally {
			db.close();
		}
	}

	/* ==================== 4. long-key tables ignore the switch (A2) ==================== */

	@Test
	public void longKeySignatureTablesIgnoreTheSignatureSwitch() throws Exception {
		List<String> off = longKeyLeg("false");
		List<String> on = longKeyLeg("true");
		assertEquals("the signature switch must not change the long-key row path", off, on);
	}

	private List<String> longKeyLeg(String signatureSwitch) throws Exception {
		System.setProperty(SIGNATURE_SWITCH, signatureSwitch);
		DBHandle db = openNativeDb();
		try {
			Table fd = createTable(db, FD_TABLE, FD_SCHEMA);
			Table fp = createTable(db, FP_TABLE, FP_SCHEMA);

			long tx = db.startTransaction();
			try {
				fd.putRecord(fdRecord(1L, "f1"));
				fd.putRecord(fdRecord(2L, "f2"));
				fp.putRecord(fpRecord(1L, 1L));
				fp.putRecord(fpRecord(2L, 1L));
			}
			finally {
				db.endTransaction(tx, true);
			}

			TableStorage fdStorage = fd.getStorageForTest();
			TableStorage fpStorage = fp.getStorageForTest();
			assertTrue("Function Definitions must stay on the native table backend",
				fdStorage instanceof NativeTableStorage);
			assertTrue("Function Parameters must stay on the native table backend",
				fpStorage instanceof NativeTableStorage);
			assertEquals("D1: Function Definitions kernel row writes", 2,
				((NativeTableStorage) fdStorage).rowWrites());
			assertEquals("D1: Function Parameters kernel row writes", 2,
				((NativeTableStorage) fpStorage).rowWrites());

			List<String> rows = new ArrayList<>();
			rows.add("fd-count=" + fd.getRecordCount());
			rows.addAll(rawRows(fd));
			rows.add("fp-count=" + fp.getRecordCount());
			rows.addAll(rawRows(fp));
			return rows;
		}
		finally {
			db.close();
		}
	}

	private static DBRecord fdRecord(long key, String name) {
		DBRecord record = FD_SCHEMA.createRecord(key);
		record.setString(0, name);
		record.setNull(1);
		record.setLongValue(2, 0L);
		record.setLongValue(3, 0L);
		record.setByteValue(4, (byte) 0);
		record.setByteValue(5, (byte) 0);
		record.setLongValue(6, -1L);
		record.setLongValue(7, key);
		record.setLongValue(8, 1_700_000_000_000L + key);
		record.setLongValue(9, 1_700_000_000_100L + key);
		return record;
	}

	private static DBRecord fpRecord(long key, long parentId) {
		DBRecord record = FP_SCHEMA.createRecord(key);
		record.setLongValue(0, parentId);
		record.setLongValue(1, 100L + key);
		record.setString(2, "p" + key);
		record.setNull(3);
		record.setIntValue(4, 0);
		record.setIntValue(5, -1);
		return record;
	}

	/* ==================== helpers ==================== */

	private static List<String> rawRows(Table table) throws IOException {
		List<String> rows = new ArrayList<>();
		for (RecordIterator it = table.iterator(); it.hasNext();) {
			DBRecord record = it.next();
			byte[] body = DBRecordCodec.encode(table.getSchema(), record);
			rows.add(Long.toHexString(record.getKey()) + "|" + HexFormat.of().formatHex(body));
		}
		return rows;
	}

	private static List<String> keyHexes(Table table) throws IOException {
		List<String> keys = new ArrayList<>();
		for (RecordIterator it = table.iterator(); it.hasNext();) {
			keys.add(HexFormat.of().formatHex(it.next().getKeyField().getBinaryData()));
		}
		return keys;
	}
}
