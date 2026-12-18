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

import java.io.File;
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
import java.util.concurrent.TimeUnit;

import org.junit.Test;

import db.*;
import db.buffers.BufferMgr;
import db.buffers.LocalBufferFile;
import generic.test.AbstractGenericTest;
import ghidra.util.task.TaskMonitor;
import utilities.util.FileUtilities;

/**
 * LS-5c M3: the constructed signature-cluster payload written through the <b>product
 * wiring</b> must land byte-for-byte identically in the switch-off (Java) leg and the
 * switch-on (kernel) leg, and the saved database must read back identically with no JVM.
 * <p>
 * This is the M1c test with the M2 seam in front of it: {@code Calling Conventions} rows
 * are no longer written by a reflective fixture call, they go through
 * {@link CallingConventionDBAdapterV0#getCallingConventionId(String, java.util.function.Consumer)}.
 * With the signature switch on that call takes
 * {@link Table#putRecordNativeFieldKey(DBRecord)}; with it off (or without a native buffer
 * manager) the adapter falls back to {@link Table#putRecord(DBRecord)}. The two long-key
 * tables keep their own path (M2 ruling A2): the global {@code ghidra.db.nativeTable.*}
 * switches own them and the signature switch only classifies them.
 * <p>
 * What the payload covers and what it deliberately does not:
 * <ul>
 * <li>{@code Function Definitions} carries a {@code Call Conv ID} pointing at a
 * {@code Calling Conventions} row the adapter just allocated, and {@code Function
 * Parameters} carries a {@code Parent ID} pointing at a {@code Function Definitions} row
 * (design §5 criterion 1 and parking condition 4).</li>
 * <li>Every wall-clock and generated-id column is pinned by the fixture ({@code Source
 * Data Type ID}, {@code Source Sync Time}, {@code Last Change Time}). The product
 * {@code DataTypeManagerDB} path stamps {@code UniversalIdGenerator.nextID()} and
 * {@code System.currentTimeMillis()}, which differ between two runs, so a cross-leg byte
 * comparison is only meaningful once the fixture fixes them.</li>
 * <li>The adapter allocates ids from {@code FIRST_CALLING_CONVENTION_ID} up to
 * {@code Byte.MAX_VALUE}, so a {@code 0xff} key can never be produced by the product path
 * (design §6 risk 3). Signed key order stays covered by M0 and M1c, not by this test.</li>
 * <li>M1 boundaries stay out of scope: a full type-6 leaf split is not implemented and a
 * variable record over the ~1014-byte inline limit is refused. The corpus is three short
 * names per table.</li>
 * </ul>
 * Evidence (rows, fields, digests, empty-table shape, Java oracle, {@code dbdump --verify})
 * is written to {@code docs/programdb/evidence/ls5c-signature/20261219-m3/}; the saved
 * {@code .gbf} files stay under {@code build/ls5c-signature/m3/} and are never committed.
 * Native-only: without the module DLL and a native buffer manager the test is skipped.
 */
public class SignatureClusterProductWiringDiffTest extends AbstractGenericTest {

	/** M2 signature-cluster switch; the only switch the two legs differ in. */
	static final String SWITCH = "ghidra.db.nativeDataTypeSignatureRowCodec.enabled";

	// NativeTableStorage and the native buffer manager gate the long-key tables.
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

	/** Product-wired corpus: the adapter allocates ids from FIRST_CALLING_CONVENTION_ID. */
	private static final String[] CONVENTIONS = { "ls5c_cdecl", "ls5c_stdcall", "ls5c_fastcall" };

	/** Pinned so two runs produce the same rows (see the class comment). */
	private static final long PINNED_SOURCE_SYNC_TIME = 1_700_000_000_000L;
	private static final long PINNED_LAST_CHANGE_TIME = 1_700_000_000_100L;

	@Test
	public void productWiringLegsAndNoJvmReadAgree() throws Exception {
		assumeNativeEnvironment();

		Path work = workDir();
		FileUtilities.deleteDir(work.toFile());
		Files.createDirectories(work);

		Leg javaLeg = runLeg(false, work.resolve("java").resolve("signature-java.gbf").toFile());
		Leg nativeLeg =
			runLeg(true, work.resolve("native").resolve("signature-native.gbf").toFile());

		// Criterion 1: the same payload through the two product legs.
		boolean emptyShapeEqual =
			shapeOnly(javaLeg.emptyShape).equals(shapeOnly(nativeLeg.emptyShape));
		boolean rowsEqual = join(javaLeg.rawRows).equals(join(nativeLeg.rawRows));
		boolean fieldsEqual = join(javaLeg.fields).equals(join(nativeLeg.fields));
		boolean digestEqual = javaLeg.digest.equals(nativeLeg.digest);
		boolean countsEqual = javaLeg.rowCounts.equals(nativeLeg.rowCounts);
		boolean conventionsEqual = javaLeg.conventions.equals(nativeLeg.conventions);
		boolean activityProof = javaLeg.kernelFieldKeyPuts == 0 && nativeLeg.kernelFieldKeyPuts == 3;

		// Criterion 3/4: Java reads the saved file back with the native backend off, and
		// dbdump --verify recomputes the same digests with no JVM at all.
		Leg javaOracle = readSaved(javaLeg.file);
		Leg nativeOracle = readSaved(nativeLeg.file);
		boolean javaOracleRows = join(javaLeg.rawRows).equals(join(javaOracle.rawRows));
		boolean nativeOracleRows = join(nativeLeg.rawRows).equals(join(nativeOracle.rawRows));

		Path dbdump = dbdumpBinary();
		Path javaOracleFile = evidenceDir().resolve("oracle-java.txt");
		Path nativeOracleFile = evidenceDir().resolve("oracle-native.txt");
		writeOracle(javaOracleFile, javaLeg.file, javaOracle.oracleLines);
		writeOracle(nativeOracleFile, nativeLeg.file, nativeOracle.oracleLines);
		String javaNoJvm = "SKIPPED (dbdump not built)\n";
		String nativeNoJvm = "SKIPPED (dbdump not built)\n";
		boolean noJvmPass = false;
		if (dbdump != null) {
			javaNoJvm = runDbdump(dbdump, javaLeg.file, javaOracleFile);
			nativeNoJvm = runDbdump(dbdump, nativeLeg.file, nativeOracleFile);
			noJvmPass = javaNoJvm.contains("RESULT: PASS") && nativeNoJvm.contains("RESULT: PASS");
		}

		boolean pass = emptyShapeEqual && rowsEqual && fieldsEqual && digestEqual && countsEqual &&
			conventionsEqual && activityProof && javaOracleRows && nativeOracleRows && noJvmPass;
		writeEvidence(javaLeg, nativeLeg, javaOracle, nativeOracle, javaNoJvm, nativeNoJvm, dbdump,
			pass);

		assertTrue("the empty-table shapes must match (root ids are allocator state)",
			emptyShapeEqual);
		assertTrue("raw rows must be byte-for-byte identical across the two product legs",
			rowsEqual);
		assertTrue("field rows must be identical", fieldsEqual);
		assertTrue("row digests must match", digestEqual);
		assertTrue("row counts must match", countsEqual);
		assertTrue("the Call Conv ID back-reference must resolve to the same names",
			conventionsEqual);
		List<Byte> expectedIds = List.of(CallingConventionDBAdapter.FIRST_CALLING_CONVENTION_ID,
			(byte) (CallingConventionDBAdapter.FIRST_CALLING_CONVENTION_ID + 1),
			(byte) (CallingConventionDBAdapter.FIRST_CALLING_CONVENTION_ID + 2));
		assertEquals("the adapter must allocate the same ids in both legs", expectedIds,
			javaLeg.ccKeys);
		assertEquals("the adapter must allocate the same ids in both legs", expectedIds,
			nativeLeg.ccKeys);
		assertEquals("switch off must not touch the kernel field-key writer", 0,
			javaLeg.kernelFieldKeyPuts);
		assertEquals("switch on must take the kernel field-key writer once per row", 3,
			nativeLeg.kernelFieldKeyPuts);
		assertTrue("the Java B+ tree must read the saved rows back", javaOracleRows);
		assertTrue("the Java B+ tree must read the kernel-written rows back", nativeOracleRows);
		assumeTrue("dbdump was not built, so the JVM-free read is not verified in this run",
			dbdump != null);
		assertTrue("dbdump --verify must pass on the Java leg:\n" + javaNoJvm, noJvmPass);
	}

	/* ==================== legs ==================== */

	private static Leg runLeg(boolean nativeEngine, File file) throws Exception {
		try (Switches ignored = new Switches(nativeEngine)) {
			DBHandle db = new DBHandle(256, 4 * 1024 * 1024);
			Leg leg;
			try {
				long tx = db.startTransaction();
				Map<String, Table> tables = new LinkedHashMap<>();
				tables.put(FD, db.createTable(FD, FD_SCHEMA));
				tables.put(FP, db.createTable(FP, FP_SCHEMA));
				Table cc = db.createTable(CC, CC_SCHEMA);
				tables.put(CC, cc);

				List<String> emptyShape = emptyShape(tables);
				List<String> conventions = writeCallingConventions(db, tables.get(CC));
				writeLongKeyWorkload(tables, conventions);
				db.endTransaction(tx, true);

				// Dump before the save: the D1 counter belongs to the writer that just
				// wrote these rows, and saveAs resets every native storage.
				leg = dump(tables, emptyShape, nativeEngine, file);
				leg.conventions = conventions;

				if (file.getParentFile() != null) {
					Files.createDirectories(file.getParentFile().toPath());
				}
				Files.deleteIfExists(file.toPath());
				db.saveAs(file, true, TaskMonitor.DUMMY);
			}
			finally {
				db.close();
			}
			return leg;
		}
	}

	/**
	 * Criterion 1, switch-dependent half: the adapter allocates and writes every
	 * {@code Calling Conventions} row. With the switch on this is
	 * {@code CallingConventionDBAdapterV0 -> Table.putRecordNativeFieldKey}; with it off it
	 * is the stock {@code Table.putRecord}.
	 * @return the allocated id of each entry in {@link #CONVENTIONS}, in order
	 */
	private static List<String> writeCallingConventions(DBHandle db, Table table) throws Exception {
		CallingConventionDBAdapterV0 adapter = new CallingConventionDBAdapterV0(db, "", false);
		List<String> allocated = new ArrayList<>();
		for (String name : CONVENTIONS) {
			byte id = adapter.getCallingConventionId(name, added -> {
				// no product event in this fixture
			});
			assertEquals("the adapter must resolve the name it just wrote", name,
				adapter.getCallingConventionName(id));
			allocated.add(id + ":" + name);
		}
		assertEquals("M2 C1: the adapter path keeps the record count authoritative", 3,
			table.getRecordCount());
		return allocated;
	}

	/**
	 * Criterion 1, switch-independent half: the two long-key tables are written by
	 * {@link Table#putRecord} (the product row write, owned by the global native-table
	 * switches, ruling A2). Timestamps and generated ids are pinned so the two legs can be
	 * compared byte for byte.
	 */
	private static void writeLongKeyWorkload(Map<String, Table> tables, List<String> conventions)
			throws IOException {
		byte first = conventionId(conventions, 0);
		byte second = conventionId(conventions, 1);
		byte third = conventionId(conventions, 2);

		Table fd = tables.get(FD);
		putFunctionDefinition(fd, 1L, "f1", "first", first, (byte) 0x00);
		putFunctionDefinition(fd, 2L, "f2", null, second, (byte) 0x01);
		putFunctionDefinition(fd, 3L, "f3", "third", third, (byte) 0x03);

		Table fp = tables.get(FP);
		putFunctionParameter(fp, 1L, 1L, 100L, "p1", null, 0, -1);
		putFunctionParameter(fp, 2L, 1L, 101L, "p2", "second", 1, 4);
		putFunctionParameter(fp, 3L, 2L, 102L, "p3", null, 0, 8);
	}

	private static byte conventionId(List<String> conventions, int index) {
		return (byte) Integer.parseInt(conventions.get(index).substring(0,
			conventions.get(index).indexOf(':')));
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
			PINNED_SOURCE_SYNC_TIME + key);
		record.setLongValue(FunctionDefinitionDBAdapterV2.V2_FUNCTION_DEF_LAST_CHANGE_TIME_COL,
			PINNED_LAST_CHANGE_TIME + key);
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

	private static void setStringOrNull(DBRecord record, int column, String value) {
		if (value == null) {
			record.setNull(column);
		}
		else {
			record.setString(column, value);
		}
	}

	/* ==================== engine proof ==================== */

	private static void assumeNativeEnvironment() throws Exception {
		try (Switches ignored = new Switches(true)) {
			DBHandle db = new DBHandle(256, 4 * 1024 * 1024);
			try {
				// DBHandle.getBufferMgr is package-private in db, so this package reaches it
				// the way M1c does (SignatureClusterRecordDiffTest:261-262).
				Method getBufferMgr = findMethod(DBHandle.class, "getBufferMgr");
				BufferMgr bmgr = (BufferMgr) invokeMethod(getBufferMgr, db);
				assumeTrue("native BufferMgr unavailable (switch off, DLL or build-id missing)",
					bmgr != null && bmgr.getNativeHandle() != 0);
			}
			finally {
				db.close();
			}
		}
	}

	/* ==================== dump / oracle ==================== */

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
			boolean nativeEngine, File file) throws Exception {
		Leg leg = new Leg(nativeEngine, emptyShape, file);
		Table cc = tables.get(CC);
		for (int i = 0; i < TABLES.length; i++) {
			String name = TABLES[i];
			Schema schema = SCHEMAS[i];
			int count = 0;
			long keyFnv = FNV_OFFSET;
			long bodyFnv = FNV_OFFSET;
			for (RecordIterator it = tables.get(name).iterator(); it.hasNext();) {
				DBRecord record = it.next();
				String key = keyHex(schema, record.getKey());
				leg.rawRows.add(name + "|" + key + "|" +
					HexFormat.of().formatHex(encodeBody(schema, record)));
				leg.fields.add(name + "|" + key + "|" + fieldLine(record));
				keyFnv = fnvKey(keyFnv, record.getKeyField());
				bodyFnv = fnvBody(bodyFnv, record);
				if (CC.equals(name)) {
					leg.ccKeys.add((byte) record.getKey());
				}
				count++;
			}
			leg.rowCounts.add(count);
			leg.oracleLines.add(digestLine(name, count, keyFnv, bodyFnv));
		}
		leg.digest = sha256(join(leg.rawRows));
		leg.kernelFieldKeyPuts = ((Long) invokeMethod(
			findMethod(Table.class, "nativeFieldKeyWriterPutsForTest"), cc)).intValue();
		return leg;
	}

	/**
	 * Criterion 3/4: reopen the saved {@code .gbf} with every native switch off, so rows
	 * are decoded by the Java B+ tree reader rather than by the kernel. This is the oracle
	 * {@code dbdump} is verified against.
	 */
	private static Leg readSaved(File file) throws Exception {
		try (Switches ignored = new Switches(false)) {
			LocalBufferFile bufferFile = new LocalBufferFile(file, true);
			Leg leg = new Leg(false, List.of(), file);
			try {
				DBHandle db = new DBHandle(bufferFile);
				try {
					for (int i = 0; i < TABLES.length; i++) {
						String name = TABLES[i];
						Schema schema = SCHEMAS[i];
						Table table = db.getTable(name);
						assertNotNull(name + " must survive the save", table);
						int count = 0;
						long keyFnv = FNV_OFFSET;
						long bodyFnv = FNV_OFFSET;
						for (RecordIterator it = table.iterator(); it.hasNext();) {
							DBRecord record = it.next();
							String key = keyHex(schema, record.getKey());
							leg.rawRows.add(name + "|" + key + "|" +
								HexFormat.of().formatHex(encodeBody(schema, record)));
							leg.fields.add(name + "|" + key + "|" + fieldLine(record));
							keyFnv = fnvKey(keyFnv, record.getKeyField());
							bodyFnv = fnvBody(bodyFnv, record);
							if (CC.equals(name)) {
								leg.ccKeys.add((byte) record.getKey());
							}
							count++;
						}
						leg.rowCounts.add(count);
						leg.oracleLines.add(digestLine(name, count, keyFnv, bodyFnv));
					}
				}
				finally {
					db.close();
				}
			}
			finally {
				bufferFile.close();
			}
			leg.digest = sha256(join(leg.rawRows));
			return leg;
		}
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

	/* ==================== dbdump oracle shape ==================== */

	private static final long FNV_OFFSET = 0xcbf29ce484222325L;
	private static final long FNV_PRIME = 0x100000001b3L;

	/**
	 * The same key hash {@code TableRawRowDigest.java} computes: a long key is its eight
	 * big-endian bytes ({@link LongField#getBinaryData()}), a byte key its single byte, so
	 * both match {@code native_reader::Database::digest()}.
	 */
	private static long fnvKey(long state, Field keyField) {
		byte[] bytes = keyField.getBinaryData();
		return bytes == null ? state : fnv(state, bytes);
	}

	/** Per column a 4-byte big-endian length (-1 for "no value") then the value bytes. */
	private static long fnvBody(long state, DBRecord record) {
		for (int col = 0; col < record.getColumnCount(); col++) {
			byte[] value = record.getBinaryData(col);
			if (value == null) {
				state = fnv(state, new byte[] { (byte) 0xff, (byte) 0xff, (byte) 0xff, (byte) 0xff });
			}
			else {
				state = fnv(state, new byte[] { (byte) (value.length >>> 24),
					(byte) (value.length >>> 16), (byte) (value.length >>> 8),
					(byte) value.length });
				state = fnv(state, value);
			}
		}
		return state;
	}

	private static long fnv(long state, byte[] bytes) {
		for (byte value : bytes) {
			state ^= value & 0xffL;
			state *= FNV_PRIME;
		}
		return state;
	}

	private static String digestLine(String name, int count, long keyFnv, long bodyFnv) {
		return "DIGEST " + name + " count=" + count + " keyfnv=" + Long.toHexString(keyFnv) +
			" bodyfnv=" + Long.toHexString(bodyFnv);
	}

	/**
	 * {@code dbdump --verify} only compares digests that carry the file they were produced
	 * from ({@code native_reader::check_provenance}), so the oracle records bytes and the
	 * whole-file FNV.
	 */
	private static void writeOracle(Path oracle, File database, List<String> digestLines)
			throws Exception {
		byte[] bytes = Files.readAllBytes(database.toPath());
		String provenance = "# db basename=" + database.getName() + " bytes=" + bytes.length +
			" sha256=" + HexFormat.of().formatHex(
				MessageDigest.getInstance("SHA-256").digest(bytes)) +
			" fnv=" + String.format("%016x", fnv(FNV_OFFSET, bytes));
		write(oracle, provenance + "\n" + join(digestLines));
	}

	private static String runDbdump(Path dbdump, File database, Path oracle) throws Exception {
		ProcessBuilder builder = new ProcessBuilder(dbdump.toString(), database.getAbsolutePath(),
			"--verify", oracle.toString());
		builder.redirectErrorStream(true);
		Process process = builder.start();
		String output = new String(process.getInputStream().readAllBytes(), StandardCharsets.UTF_8);
		if (!process.waitFor(180, TimeUnit.SECONDS)) {
			process.destroyForcibly();
			return "exit=timeout\n" + output;
		}
		return "exit=" + process.exitValue() + "\n" + output;
	}

	private static Path dbdumpBinary() {
		String property = System.getProperty("ls5c.m3.dbdump");
		if (property != null && !property.isBlank()) {
			return Path.of(property);
		}
		Path release = repoRoot().resolve("native/ghidra-native/target/release");
		Path candidate = release.resolve(
			System.getProperty("os.name", "").toLowerCase().contains("win") ? "dbdump.exe"
					: "dbdump");
		return Files.isRegularFile(candidate) ? candidate : null;
	}

	/* ==================== evidence ==================== */

	private static void writeEvidence(Leg javaLeg, Leg nativeLeg, Leg javaOracle, Leg nativeOracle,
			String javaNoJvm, String nativeNoJvm, Path dbdump, boolean pass) throws Exception {
		Path dir = evidenceDir();
		Files.createDirectories(dir);
		write(dir.resolve("rows-java.txt"), join(javaLeg.rawRows));
		write(dir.resolve("rows-native.txt"), join(nativeLeg.rawRows));
		write(dir.resolve("fields-java.txt"), join(javaLeg.fields));
		write(dir.resolve("fields-native.txt"), join(nativeLeg.fields));
		write(dir.resolve("empty-shape-java.txt"), join(javaLeg.emptyShape));
		write(dir.resolve("empty-shape-native.txt"), join(nativeLeg.emptyShape));
		write(dir.resolve("digest-java.txt"), digestFile(javaLeg));
		write(dir.resolve("digest-native.txt"), digestFile(nativeLeg));
		write(dir.resolve("nojvm-java.txt"), javaNoJvm);
		write(dir.resolve("nojvm-native.txt"), nativeNoJvm);
		write(dir.resolve("summary.txt"),
			summary(javaLeg, nativeLeg, javaOracle, nativeOracle, dbdump, pass));
	}

	private static String digestFile(Leg leg) {
		return leg.digest + "  rows=" + total(leg.rowCounts) + "\n";
	}

	private static String summary(Leg javaLeg, Leg nativeLeg, Leg javaOracle, Leg nativeOracle,
			Path dbdump, boolean pass) {
		StringBuilder sb = new StringBuilder();
		sb.append("slice=LS-5c\n");
		sb.append("stage=M3\n");
		sb.append("result=").append(pass ? "PASS" : "FAIL").append('\n');
		sb.append("switch=").append(SWITCH).append('\n');
		sb.append("java.version=").append(System.getProperty("java.version")).append('\n');
		sb.append("os.name=").append(System.getProperty("os.name")).append('\n');
		sb.append("nativeTableDll=")
				.append(System.getProperty("ghidra.db.nativeTable.dll", "<unset>"))
				.append('\n');
		sb.append("dbdump=").append(dbdump == null ? "<absent>" : dbdump).append('\n');
		sb.append("rowCounts.java=").append(javaLeg.rowCounts).append('\n');
		sb.append("rowCounts.native=").append(nativeLeg.rowCounts).append('\n');
		sb.append("digest.java=").append(javaLeg.digest).append('\n');
		sb.append("digest.native=").append(nativeLeg.digest).append('\n');
		sb.append("digest.match=").append(javaLeg.digest.equals(nativeLeg.digest)).append('\n');
		sb.append("digest.oracle.java=").append(javaOracle.digest).append('\n');
		sb.append("digest.oracle.native=").append(nativeOracle.digest).append('\n');
		sb.append("conventions.java=").append(javaLeg.conventions).append('\n');
		sb.append("conventions.native=").append(nativeLeg.conventions).append('\n');
		sb.append("ccIds.java=").append(javaLeg.ccKeys).append('\n');
		sb.append("ccIds.native=").append(nativeLeg.ccKeys).append('\n');
		sb.append("kernelFieldKeyPuts.java=").append(javaLeg.kernelFieldKeyPuts).append('\n');
		sb.append("kernelFieldKeyPuts.native=").append(nativeLeg.kernelFieldKeyPuts).append('\n');
		sb.append("note=empty-table shape is compared without |root=: buffer ids are "
				+ "allocator state, not row shape; a 0-row table proves no row equivalence\n");
		sb.append("note=the adapter allocates ids 2..127, so a 0xff key can not be produced by "
				+ "the product path; signed key order stays with M0 and M1c\n");
		sb.append("note=type-6 full-leaf split and >~1014-byte variable records are outside "
				+ "M1/M2/M3\n");
		return sb.toString();
	}

	private static List<String> shapeOnly(List<String> lines) {
		List<String> shape = new ArrayList<>();
		for (String line : lines) {
			shape.add(line.replaceAll("\\|root=-?\\d+", ""));
		}
		return shape;
	}

	private static Path evidenceDir() {
		String property = System.getProperty("ls5c.m3.evidenceDir");
		if (property != null && !property.isBlank()) {
			return Path.of(property);
		}
		return repoRoot().resolve("docs/programdb/evidence/ls5c-signature/20261219-m3");
	}

	private static Path workDir() {
		String property = System.getProperty("ls5c.m3.workDir");
		if (property != null && !property.isBlank()) {
			return Path.of(property);
		}
		return repoRoot().resolve("build/ls5c-signature/m3");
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
		Files.createDirectories(file.getParent());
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

	private static byte[] encodeBody(Schema schema, DBRecord record) throws Exception {
		Class<?> codecClass = Class.forName("db.DBRecordCodec");
		Method encode = findMethod(codecClass, "encode", Schema.class, DBRecord.class);
		return (byte[]) invokeMethod(encode, null, schema, record);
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

	private static final class Leg {
		final boolean nativeEngine;
		final List<String> emptyShape;
		final List<String> rawRows = new ArrayList<>();
		final List<String> fields = new ArrayList<>();
		final List<Integer> rowCounts = new ArrayList<>();
		final List<Byte> ccKeys = new ArrayList<>();
		final List<String> oracleLines = new ArrayList<>();
		final File file;
		String digest;
		List<String> conventions = List.of();
		int kernelFieldKeyPuts;

		Leg(boolean nativeEngine, List<String> emptyShape, File file) {
			this.nativeEngine = nativeEngine;
			this.emptyShape = emptyShape;
			this.file = file;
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
