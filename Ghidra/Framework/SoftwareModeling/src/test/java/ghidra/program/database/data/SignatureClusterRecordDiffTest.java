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
package ghidra.program.database.data;

import static org.junit.Assert.*;
import static org.junit.Assume.assumeTrue;

import java.io.IOException;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.HexFormat;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

import org.junit.Test;

import db.*;
import db.buffers.BufferMgr;
import generic.test.AbstractGenericTest;

/**
 * LS-5c M1c: the constructed signature-cluster payload, encoded once through the
 * Java row path and once through the M1 kernel path, must produce identical raw
 * rows (and identical digests).
 * <p>
 * The payload covers all three tables together: {@code Function Definitions}
 * carries a {@code Call Conv ID} back-reference to a {@code Calling Conventions}
 * row, and {@code Function Parameters} carries a {@code Parent ID} back-reference
 * to a {@code Function Definitions} row. The Calling Conventions corpus is
 * {@code ff/02/03}, so the byte-key table only matches if both engines use Java's
 * signed byte order.
 * <p>
 * This test deliberately runs before M2 product wiring. The long-key tables
 * already route through {@code db.NativeTableStorage}; Calling Conventions is
 * driven through the package-private {@code db.NativeFieldKeyTable} body overload
 * by reflection (the same pattern LS-5b uses for its package-private codec). The
 * M1 switch is asserted, but it has no production binding yet: this test is the
 * fixture-level binding, and M2 still owes the adapter wiring, record-count
 * bookkeeping and rollback behaviour.
 * <p>
 * M1 boundaries are intentionally not exercised: a full type-6 leaf split is not
 * implemented, and a variable record over the ~1014-byte inline limit is refused.
 * The corpus is three short names per table and asserts both bounds.
 */
public class SignatureClusterRecordDiffTest extends AbstractGenericTest {

	/** M1 signature-cluster switch; also asserted per leg. */
	static final String SWITCH = "ghidra.db.nativeDataTypeSignatureRowCodec.enabled";

	// NativeTableStorage gates on all three before the LS-5a/b row codecs apply.
	private static final String TABLE_SWITCH = "ghidra.db.nativeTable.enabled";
	private static final String BUFFERMGR_SWITCH = "ghidra.db.nativeBufferMgr.enabled";
	private static final String MANAGED_SWITCH = "ghidra.db.nativeManaged.enabled";

	private static final String FD = FunctionDefinitionDBAdapter.FUNCTION_DEF_TABLE_NAME;
	private static final String FP = FunctionParameterAdapter.PARAMETER_TABLE_NAME;
	private static final String CC = CallingConventionDBAdapter.CALLING_CONVENTION_TABLE_NAME;

	private static final Schema FD_SCHEMA = FunctionDefinitionDBAdapterV2.V2_FUN_DEF_SCHEMA;
	private static final Schema FP_SCHEMA = FunctionParameterAdapterV1.V1_PARAMETER_SCHEMA;
	private static final Schema CC_SCHEMA = CallingConventionDBAdapterV0.V0_CALLING_CONVENTION_SCHEMA;

	private static final String[] TABLES = { FD, FP, CC };
	private static final Schema[] SCHEMAS = { FD_SCHEMA, FP_SCHEMA, CC_SCHEMA };

	private static final List<CcRow> CC_CORPUS = List.of(
		new CcRow((byte) 0xff, "cdecl"),
		new CcRow((byte) 0x02, "stdcall"),
		new CcRow((byte) 0x03, "fastcall"));

	@Test
	public void testJavaAndNativeLegsProduceIdenticalSignatureRows() throws Exception {
		Leg javaLeg = runLeg(false);
		Leg nativeLeg = runLeg(true);

		boolean emptyEqual = join(javaLeg.emptyShape).equals(join(nativeLeg.emptyShape));
		boolean rowsEqual = join(javaLeg.rawRows).equals(join(nativeLeg.rawRows));
		boolean fieldsEqual = join(javaLeg.fields).equals(join(nativeLeg.fields));
		boolean digestEqual = javaLeg.digest.equals(nativeLeg.digest);
		boolean countsEqual = javaLeg.rowCounts.equals(nativeLeg.rowCounts);
		boolean ccOrder = List.of("ff", "02", "03").equals(javaLeg.ccKeys) &&
			javaLeg.ccKeys.equals(nativeLeg.ccKeys);
		boolean pass = emptyEqual && rowsEqual && fieldsEqual && digestEqual &&
			countsEqual && ccOrder;

		// Write the evidence before asserting so a red run still leaves the diff.
		writeEvidence(javaLeg, nativeLeg, pass);

		assertTrue("empty-table shapes must match", emptyEqual);
		assertTrue("raw row streams must be byte-for-byte identical", rowsEqual);
		assertTrue("field row streams must be identical", fieldsEqual);
		assertTrue("digests must match", digestEqual);
		assertTrue("row counts must match", countsEqual);
		assertTrue("Calling Conventions must read in Java signed byte order: " + javaLeg.ccKeys,
			ccOrder);
	}

	/* ==================== legs ==================== */

	private static Leg runLeg(boolean nativeEngine) throws Exception {
		try (Switches ignored = new Switches(nativeEngine)) {
			DBHandle db = new DBHandle();
			try {
				long tx = db.startTransaction();
				Map<String, Table> tables = new LinkedHashMap<>();
				for (int i = 0; i < TABLES.length; i++) {
					tables.put(TABLES[i], db.createTable(TABLES[i], SCHEMAS[i]));
				}
				assertSwitch(nativeEngine);

				List<String> emptyShape = emptyShape(tables);
				writeLongKeyWorkload(tables);
				writeCallingConventions(db, tables.get(CC), nativeEngine);
				db.endTransaction(tx, true);

				requireEngines(tables, nativeEngine);
				return dump(tables, emptyShape, nativeEngine);
			}
			finally {
				db.close();
			}
		}
	}

	private static void assertSwitch(boolean nativeEngine) {
		assertEquals("the M1 switch must follow the leg", nativeEngine,
			DataTypeSignatureNativeRowSwitch.isEnabled());
		DataTypeSignatureNativeRowSwitch.Table[] expected = {
			DataTypeSignatureNativeRowSwitch.Table.FUNCTION_DEFINITIONS,
			DataTypeSignatureNativeRowSwitch.Table.FUNCTION_PARAMETERS,
			DataTypeSignatureNativeRowSwitch.Table.CALLING_CONVENTIONS
		};
		for (int i = 0; i < TABLES.length; i++) {
			DataTypeSignatureNativeRowSwitch.Table actual =
				DataTypeSignatureNativeRowSwitch.forSchema(SCHEMAS[i]);
			if (nativeEngine) {
				assertEquals(TABLES[i] + " must be classified by the M1 switch", expected[i],
					actual);
			}
			else {
				assertNull(TABLES[i] + " must stay on the Java path when the switch is off",
					actual);
			}
		}
	}

	/* ==================== workload ==================== */

	private static void writeLongKeyWorkload(Map<String, Table> tables) throws IOException {
		Table fd = tables.get(FD);
		putFunctionDefinition(fd, 1L, "f1", "first", (byte) 0xff, (byte) 0x00);
		putFunctionDefinition(fd, 2L, "f2", null, (byte) 0x02, (byte) 0x01);
		putFunctionDefinition(fd, 3L, "f3", "third", (byte) 0x03, (byte) 0x03);

		Table fp = tables.get(FP);
		putFunctionParameter(fp, 1L, 1L, 100L, "p1", null, 0, -1);
		putFunctionParameter(fp, 2L, 1L, 101L, "p2", "second", 1, 4);
		putFunctionParameter(fp, 3L, 2L, 102L, "p3", null, 0, 8);
	}

	private static void putFunctionDefinition(Table table, long key, String name, String comment,
			byte callConvId, byte flags) throws IOException {
		DBRecord record = FD_SCHEMA.createRecord(key);
		record.setString(FunctionDefinitionDBAdapterV2.V2_FUNCTION_DEF_NAME_COL, name);
		setStringOrNull(record, FunctionDefinitionDBAdapterV2.V2_FUNCTION_DEF_COMMENT_COL, comment);
		record.setLongValue(FunctionDefinitionDBAdapterV2.V2_FUNCTION_DEF_CAT_ID_COL, 0L);
		record.setLongValue(FunctionDefinitionDBAdapterV2.V2_FUNCTION_DEF_RETURN_ID_COL, 0L);
		record.setByteValue(FunctionDefinitionDBAdapterV2.V2_FUNCTION_DEF_FLAGS_COL, flags);
		record.setByteValue(FunctionDefinitionDBAdapterV2.V2_FUNCTION_DEF_CALLCONV_COL, callConvId);
		record.setLongValue(FunctionDefinitionDBAdapterV2.V2_FUNCTION_DEF_SOURCE_ARCHIVE_ID_COL,
			-1L);
		record.setLongValue(FunctionDefinitionDBAdapterV2.V2_FUNCTION_DEF_UNIVERSAL_DT_ID_COL, key);
		record.setLongValue(FunctionDefinitionDBAdapterV2.V2_FUNCTION_DEF_SOURCE_SYNC_TIME_COL,
			1_700_000_000_000L + key);
		record.setLongValue(FunctionDefinitionDBAdapterV2.V2_FUNCTION_DEF_LAST_CHANGE_TIME_COL,
			1_700_000_000_100L + key);
		table.putRecord(record);
	}

	private static void putFunctionParameter(Table table, long key, long parentId, long dataTypeId,
			String name, String comment, int ordinal, int dataTypeLength) throws IOException {
		DBRecord record = FP_SCHEMA.createRecord(key);
		record.setLongValue(FunctionParameterAdapterV1.V1_PARAMETER_PARENT_ID_COL, parentId);
		record.setLongValue(FunctionParameterAdapterV1.V1_PARAMETER_DT_ID_COL, dataTypeId);
		record.setString(FunctionParameterAdapterV1.V1_PARAMETER_NAME_COL, name);
		setStringOrNull(record, FunctionParameterAdapterV1.V1_PARAMETER_COMMENT_COL, comment);
		record.setIntValue(FunctionParameterAdapterV1.V1_PARAMETER_ORDINAL_COL, ordinal);
		record.setIntValue(FunctionParameterAdapterV1.V1_PARAMETER_DT_LENGTH_COL, dataTypeLength);
		table.putRecord(record);
	}

	private static void writeCallingConventions(DBHandle db, Table table, boolean nativeEngine)
			throws Exception {
		if (nativeEngine) {
			Object writer = openNativeWriter(db, table);
			if (writer == null) {
				assumeTrue("native field-key writer unavailable (DLL/build id/native manager)",
					false);
			}
			int totalBody = 0;
			try {
				for (CcRow row : CC_CORPUS) {
					DBRecord record = CC_SCHEMA.createRecord(new ByteField(row.key));
					record.setString(CallingConventionDBAdapterV0.V0_CALLING_CONVENTION_NAME_COL,
						row.name);
					byte[] body = encodeBody(CC_SCHEMA, record);
					assertTrue("M1 type-6 inline limit exceeded: " + body.length,
						body.length < 1000);
					totalBody += body.length;
					int newRoot = nativePut(writer, new byte[] { row.key }, body);
					invokeMethod(findMethod(Table.class, "updateRootBufferIdFromNative", int.class),
						table, newRoot);
				}
			}
			finally {
				((AutoCloseable) writer).close();
			}
			assertTrue("M1c corpus must fit in one type-6 leaf", totalBody < 2000);
			return;
		}

		for (CcRow row : CC_CORPUS) {
			DBRecord record = CC_SCHEMA.createRecord(new ByteField(row.key));
			record.setString(CallingConventionDBAdapterV0.V0_CALLING_CONVENTION_NAME_COL,
				row.name);
			table.putRecord(record);
		}
	}

	private static void setStringOrNull(DBRecord record, int column, String value) {
		if (value == null) {
			record.setNull(column);
		}
		else {
			record.setString(column, value);
		}
	}

	/* ==================== native field-key body writer ==================== */

	private static Object openNativeWriter(DBHandle db, Table table) throws Exception {
		Method getBufferMgr = findMethod(DBHandle.class, "getBufferMgr");
		BufferMgr bmgr = (BufferMgr) invokeMethod(getBufferMgr, db);
		Class<?> writerClass = Class.forName("db.NativeFieldKeyTable");
		Method open = findMethod(writerClass, "open", BufferMgr.class, int.class, byte.class,
			int.class, byte[].class);
		return invokeMethod(open, null, bmgr, table.getRootBufferIdForNative(), (byte) 0x00,
			CC_SCHEMA.getVersion(), nonKeyFieldTypes(CC_SCHEMA));
	}

	private static int nativePut(Object writer, byte[] key, byte[] body) throws Exception {
		Method put = findMethod(writer.getClass(), "put", byte[].class, byte[].class);
		return ((Integer) invokeMethod(put, writer, key, body)).intValue();
	}

	private static byte[] encodeBody(Schema schema, DBRecord record) throws Exception {
		Class<?> codecClass = Class.forName("db.DBRecordCodec");
		Method encode = findMethod(codecClass, "encode", Schema.class, DBRecord.class);
		return (byte[]) invokeMethod(encode, null, schema, record);
	}

	/**
	 * {@code Schema.getEncodedFieldTypes()} already excludes the key column
	 * ({@code db/Schema.java:472-489}). Do not slice the first body column: for a
	 * one-String-column table such as Calling Conventions that would hand the kernel
	 * an empty field-type list, select {@code FkMode::Fixed(0)} and fail the body
	 * length check with -101. {@code NativeTableStorage.java:645} passes the same
	 * array unchanged.
	 */
	private static byte[] nonKeyFieldTypes(Schema schema) throws Exception {
		Method encoded = findMethod(Schema.class, "getEncodedFieldTypes");
		return (byte[]) invokeMethod(encoded, schema);
	}

	/* ==================== engine gate ==================== */

	private static void requireEngines(Map<String, Table> tables, boolean nativeEngine)
			throws Exception {
		for (String name : new String[] { FD, FP }) {
			Table table = tables.get(name);
			Method projection = findMethod(Table.class, "nativeProjectionHandle");
			if (nativeEngine) {
				invokeMethod(findMethod(Table.class, "resetNativeStorage"), table);
				long handle = ((Long) invokeMethod(projection, table)).longValue();
				assumeTrue("native table storage must be live for " + name, handle != 0L);
				assertTrue("native storage must own " + name,
					(Boolean) invokeMethod(findMethod(Table.class, "hasNativeStorageForTest"),
						table));
			}
			else {
				assertEquals("Java leg must not open native storage for " + name, 0L,
					((Long) invokeMethod(projection, table)).longValue());
			}
		}
		Table cc = tables.get(CC);
		assertTrue("Calling Conventions must publish a root", cc.getRootBufferIdForNative() > 0);
	}

	/* ==================== dump ==================== */

	private static List<String> emptyShape(Map<String, Table> tables) throws Exception {
		Method encoded = findMethod(Schema.class, "getEncodedFieldTypes");
		Method fieldType = findMethod(Field.class, "getFieldType");
		List<String> lines = new ArrayList<>();
		for (int i = 0; i < TABLES.length; i++) {
			Table table = tables.get(TABLES[i]);
			Schema schema = SCHEMAS[i];
			int rows = 0;
			for (RecordIterator it = table.iterator(); it.hasNext(); it.next()) {
				rows++;
			}
			byte keyType = (Byte) invokeMethod(fieldType, schema.getKeyFieldType());
			byte[] fieldTypes = (byte[]) invokeMethod(encoded, schema);
			lines.add(TABLES[i] + "|version=" + schema.getVersion() +
				"|keyType=0x" + String.format("%02x", keyType & 0xff) +
				"|fieldTypes=0x" + HexFormat.of().formatHex(fieldTypes) +
				"|root=" + table.getRootBufferIdForNative() +
				"|iteratorRows=" + rows +
				"|mirrorCount=" + table.getRecordCount());
		}
		return lines;
	}

	private static Leg dump(Map<String, Table> tables, List<String> emptyShape,
			boolean nativeEngine) throws Exception {
		List<String> rawRows = new ArrayList<>();
		List<String> fields = new ArrayList<>();
		List<Integer> rowCounts = new ArrayList<>();
		List<String> ccKeys = new ArrayList<>();
		for (int i = 0; i < TABLES.length; i++) {
			String name = TABLES[i];
			Schema schema = SCHEMAS[i];
			Table table = tables.get(name);
			int count = 0;
			for (RecordIterator it = table.iterator(); it.hasNext();) {
				DBRecord record = it.next();
				String key = keyHex(schema, record.getKey());
				rawRows.add(name + "|" + key + "|" +
					HexFormat.of().formatHex(encodeBody(schema, record)));
				fields.add(name + "|" + key + "|" + fieldLine(record));
				if (CC.equals(name)) {
					ccKeys.add(key);
				}
				count++;
			}
			rowCounts.add(count);
		}
		return new Leg(nativeEngine, emptyShape, rawRows, fields,
			sha256(join(rawRows)), rowCounts, ccKeys);
	}

	private static String keyHex(Schema schema, long key) {
		return schema.getKeyFieldType() instanceof ByteField
				? String.format("%02x", key & 0xff)
				: String.format("%016x", key);
	}

	private static String fieldLine(DBRecord record) {
		StringBuilder sb = new StringBuilder();
		for (int col = 0; col < record.getColumnCount(); col++) {
			if (col > 0) {
				sb.append('|');
			}
			byte[] binary = record.getBinaryData(col);
			if (binary != null) {
				sb.append(HexFormat.of().formatHex(binary));
			}
			else {
				sb.append(escape(String.valueOf(record.getFieldValue(col))));
			}
		}
		return sb.toString();
	}

	private static String escape(String value) {
		return value.replace("\\", "\\\\").replace("|", "\\|").replace("\n", "\\n")
				.replace("\r", "\\r");
	}

	/* ==================== evidence ==================== */

	private static void writeEvidence(Leg javaLeg, Leg nativeLeg, boolean pass) throws Exception {
		Path dir = evidenceDir();
		Files.createDirectories(dir);
		write(dir.resolve("rows-java.txt"), join(javaLeg.rawRows));
		write(dir.resolve("rows-native.txt"), join(nativeLeg.rawRows));
		write(dir.resolve("fields-java.txt"), join(javaLeg.fields));
		write(dir.resolve("fields-native.txt"), join(nativeLeg.fields));
		write(dir.resolve("empty-shape-java.txt"), join(javaLeg.emptyShape));
		write(dir.resolve("empty-shape-native.txt"), join(nativeLeg.emptyShape));
		write(dir.resolve("digest-java.txt"), digestLine(javaLeg));
		write(dir.resolve("digest-native.txt"), digestLine(nativeLeg));
		write(dir.resolve("summary.txt"), summary(javaLeg, nativeLeg, pass));
	}

	private static String digestLine(Leg leg) {
		return leg.digest + "  rows=" + total(leg.rowCounts) + "\n";
	}

	private static String summary(Leg javaLeg, Leg nativeLeg, boolean pass) {
		StringBuilder sb = new StringBuilder();
		sb.append("slice=LS-5c\n");
		sb.append("stage=M1c\n");
		sb.append("result=").append(pass ? "PASS" : "FAIL").append('\n');
		sb.append("switch=").append(SWITCH).append('\n');
		sb.append("java.version=").append(System.getProperty("java.version")).append('\n');
		sb.append("os.name=").append(System.getProperty("os.name")).append('\n');
		sb.append("user.dir=").append(System.getProperty("user.dir")).append('\n');
		sb.append("nativeTableDll=")
				.append(System.getProperty("ghidra.db.nativeTable.dll", "<unset>"))
				.append('\n');
		sb.append("rowCounts.java=").append(javaLeg.rowCounts).append('\n');
		sb.append("rowCounts.native=").append(nativeLeg.rowCounts).append('\n');
		sb.append("digest.java=").append(javaLeg.digest).append('\n');
		sb.append("digest.native=").append(nativeLeg.digest).append('\n');
		sb.append("digest.match=").append(javaLeg.digest.equals(nativeLeg.digest)).append('\n');
		sb.append("ccKeyOrder.java=").append(javaLeg.ccKeys).append('\n');
		sb.append("ccKeyOrder.native=").append(nativeLeg.ccKeys).append('\n');
		sb.append("note=CC native row count is counted from the iterator; Table.getRecordCount() "
				+ "is not authoritative until M2 adds count/max bookkeeping\n");
		sb.append("note=type-6 full-leaf split and >~1014-byte variable records are outside "
				+ "M1/M1c\n");
		return sb.toString();
	}

	private static Path evidenceDir() {
		String property = System.getProperty("ls5c.m1c.evidenceDir");
		if (property != null && !property.isBlank()) {
			return Path.of(property);
		}
		return repoRoot().resolve("docs/programdb/evidence/ls5c-signature/20261219-m1c");
	}

	private static Path repoRoot() {
		Path path = Path.of(System.getProperty("user.dir", ".")).toAbsolutePath();
		while (path != null) {
			if (Files.isRegularFile(path.resolve("settings.gradle"))) {
				return path;
			}
			path = path.getParent();
		}
		return Path.of(".").toAbsolutePath();
	}

	private static void write(Path file, String text) throws IOException {
		Files.writeString(file, text, StandardCharsets.UTF_8);
	}

	private static String join(List<String> lines) {
		return String.join("\n", lines) + "\n";
	}

	private static int total(List<Integer> counts) {
		int total = 0;
		for (int count : counts) {
			total += count;
		}
		return total;
	}

	private static String sha256(String text) throws Exception {
		MessageDigest digest = MessageDigest.getInstance("SHA-256");
		return HexFormat.of().formatHex(digest.digest(text.getBytes(StandardCharsets.UTF_8)));
	}

	/* ==================== reflection ==================== */

	private static Method findMethod(Class<?> type, String name, Class<?>... parameters)
			throws Exception {
		for (Class<?> current = type; current != null; current = current.getSuperclass()) {
			try {
				Method method = current.getDeclaredMethod(name, parameters);
				method.setAccessible(true);
				return method;
			}
			catch (NoSuchMethodException e) {
				// walk up
			}
		}
		throw new NoSuchMethodException(type.getName() + "." + name);
	}

	private static Object invokeMethod(Method method, Object target, Object... arguments)
			throws Exception {
		try {
			return method.invoke(target, arguments);
		}
		catch (InvocationTargetException e) {
			Throwable cause = e.getCause();
			if (cause instanceof Exception) {
				throw (Exception) cause;
			}
			if (cause instanceof Error) {
				throw (Error) cause;
			}
			throw e;
		}
	}

	/* ==================== value types ==================== */

	private static final class CcRow {
		final byte key;
		final String name;

		CcRow(byte key, String name) {
			this.key = key;
			this.name = name;
		}
	}

	private static final class Leg {
		final boolean nativeEngine;
		final List<String> emptyShape;
		final List<String> rawRows;
		final List<String> fields;
		final String digest;
		final List<Integer> rowCounts;
		final List<String> ccKeys;

		Leg(boolean nativeEngine, List<String> emptyShape, List<String> rawRows,
				List<String> fields, String digest, List<Integer> rowCounts,
				List<String> ccKeys) {
			this.nativeEngine = nativeEngine;
			this.emptyShape = emptyShape;
			this.rawRows = rawRows;
			this.fields = fields;
			this.digest = digest;
			this.rowCounts = rowCounts;
			this.ccKeys = ccKeys;
		}
	}

	/** Installs / restores the four gates around every handle creation and read. */
	private static final class Switches implements AutoCloseable {
		private static final String[] KEYS =
			{ SWITCH, TABLE_SWITCH, BUFFERMGR_SWITCH, MANAGED_SWITCH };
		private final String[] old = new String[KEYS.length];

		Switches(boolean nativeEngine) {
			for (int i = 0; i < KEYS.length; i++) {
				old[i] = System.getProperty(KEYS[i]);
				System.setProperty(KEYS[i], Boolean.toString(nativeEngine));
			}
		}

		@Override
		public void close() {
			for (int i = 0; i < KEYS.length; i++) {
				if (old[i] == null) {
					System.clearProperty(KEYS[i]);
				}
				else {
					System.setProperty(KEYS[i], old[i]);
				}
			}
		}
	}
}
