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
// LS-8 M1 diagnostic only: dump secondary-index keys from a .gbf on the Java leg.
//
// This test is inert unless LS8_KEYFNV_DB names a database; it is a probe, not a gate.
// For every "Table#column" it prints the keys in index order under two bases:
//
//   key0 = what TableRawDigest.java hashes today:
//            indexedValue.getBinaryData()          (StringField: value bytes, NO prefix)
//          + primaryKey.getBinaryData()            (8-byte big-endian long)
//   key1 = the stored IndexField encoding: produced by the production codec itself
//            (new IndexField(value, primaryKey).write), so it includes the 4-byte
//            length prefix of a variable-length value and IndexField's 64-byte
//            truncation. For fixed-width indexed values it equals key0.
//
// and count / key type / root / schema field types plus both keyfnv values. The Rust
// ls8_keyfnv_probe reads the dump and compares both bases with the kernel's raw index
// keys from the same file, so "order" and "encoding" can be told apart instead of guessed.
//
// CI:
//   LS8_KEYFNV_DB=<db.1.gbf> LS8_KEYFNV_JAVA_OUT=<out>/java-keys.txt \
//     gradle :DB:test --tests db.Ls8IndexKeyfnvProbeTest
package db;

import static org.junit.Assert.fail;

import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;

import org.junit.Assume;
import org.junit.Test;

public class Ls8IndexKeyfnvProbeTest {

	private static final long FNV_OFFSET = 0xcbf29ce484222325L;
	private static final long FNV_PRIME = 0x100000001b3L;

	/** Keys printed in full; every key is hashed regardless. */
	private static final int PROBE_KEYS = 16;

	/**
	 * {@code TableRecord.BUFFER_ID_COLUMN}: the constant is private, the column position is
	 * fixed by the master-table schema ({@code TableRecord.java:32}).
	 */
	private static final int TABLE_RECORD_ROOT_COLUMN = 2;

	/**
	 * The six M1 mismatches (all IndexField(String,Long)), a seventh 0x34 table that the M1
	 * table set may not include (Symbols#9), and two 0x33 controls.
	 */
	private static final String DEFAULT_TABLES =
		"Symbols#0,Symbols#10,Fragment Table0#0,Module Table0#0,Trees#0,Bookmarks0#1," +
			"Symbols#9,Relocations#0,Comment History#0";

	private static final byte[] EMPTY = new byte[0];

	@Test
	public void dumpIndexKeys() throws Exception {
		String dbPath = System.getenv("LS8_KEYFNV_DB");
		Assume.assumeTrue("LS8_KEYFNV_DB not set: LS-8 keyfnv probe skipped",
			dbPath != null && !dbPath.isBlank());
		File dbFile = new File(dbPath);
		if (!dbFile.isFile()) {
			fail("LS8_KEYFNV_DB does not name a file: " + dbPath);
		}

		String tables = envOrDefault("LS8_KEYFNV_TABLES", DEFAULT_TABLES);
		List<String> lines = new ArrayList<>();
		DBHandle handle = new DBHandle(dbFile);
		try {
			MasterTable master = handle.getMasterTable();
			for (String spec : tables.split(",")) {
				String trimmed = spec.trim();
				if (!trimmed.isEmpty()) {
					dumpOne(handle, master, trimmed, lines);
				}
			}
		}
		finally {
			handle.close();
		}

		for (String line : lines) {
			System.out.println(line);
		}
		String outPath = System.getenv("LS8_KEYFNV_JAVA_OUT");
		if (outPath != null && !outPath.isBlank()) {
			Path path = Path.of(outPath);
			if (path.getParent() != null) {
				Files.createDirectories(path.getParent());
			}
			Files.write(path, lines, StandardCharsets.UTF_8);
			System.out.println("JAVA_DUMP\t" + path.toAbsolutePath());
		}
	}

	private static void dumpOne(DBHandle handle, MasterTable master, String spec,
			List<String> out) throws IOException {
		int hash = spec.lastIndexOf('#');
		if (hash <= 0 || hash == spec.length() - 1) {
			out.add("ERROR\t" + spec + "\tbad_spec=1");
			return;
		}
		String name = spec.substring(0, hash);
		int column;
		try {
			column = Integer.parseInt(spec.substring(hash + 1));
		}
		catch (NumberFormatException e) {
			out.add("ERROR\t" + spec + "\tbad_column=1");
			return;
		}

		Table table = handle.getTable(name);
		if (table == null) {
			out.add("ERROR\t" + spec + "\tmissing_table=1");
			return;
		}
		TableRecord indexRecord = null;
		for (TableRecord record : master.getTableRecords()) {
			if (record.getName().equals(name) && record.getIndexedColumn() == column) {
				indexRecord = record;
				break;
			}
		}
		if (indexRecord == null) {
			out.add("ERROR\t" + spec + "\tmissing_index=1");
			return;
		}

		Schema indexSchema = indexRecord.getSchema();
		int keyType = indexSchema.getEncodedKeyFieldType() & 0xff;
		int root = indexRecord.getRecord().getIntValue(TABLE_RECORD_ROOT_COLUMN);
		Schema primarySchema = table.getSchema();
		Field keyPrototype = indexSchema.getKeyFieldType();

		long keyFnv0 = FNV_OFFSET;
		long keyFnv1 = FNV_OFFSET;
		int count = 0;
		int nullValues = 0;
		List<byte[]> keys0 = new ArrayList<>();
		List<byte[]> keys1 = new ArrayList<>();

		RecordIterator it = table.indexIterator(column);
		while (it.hasNext()) {
			DBRecord rec = it.next();
			if (rec == null) {
				continue;
			}
			Field valueField = rec.getFieldValue(column);
			byte[] value = valueField.getBinaryData();
			byte[] pk = rec.getKeyField().getBinaryData();
			if (value == null) {
				nullValues++;
			}
			byte[] key0 = concat(value == null ? EMPTY : value, pk);
			byte[] key1 = storedKey(keyPrototype, valueField, rec.getKeyField(), key0);
			keyFnv0 = fnv(keyFnv0, key0);
			keyFnv1 = fnv(keyFnv1, key1);
			if (count < PROBE_KEYS) {
				keys0.add(key0);
				keys1.add(key1);
			}
			count++;
		}

		out.add(String.format(
			"JAVA\t%s\tcount=%d\tkeytype=0x%02x\troot=%d\tfields=%s\tprimary_fields=%s" +
				"\tprimary_keytype=0x%02x\tnulls=%d\tkeyfnv0=%016x\tkeyfnv1=%016x",
			spec, count, keyType, root, hexCsv(indexSchema.getEncodedFieldTypes()),
			hexCsv(primarySchema.getEncodedFieldTypes()),
			primarySchema.getEncodedKeyFieldType() & 0xff, nullValues, keyFnv0, keyFnv1));
		emitKeys(out, "JAVAKEY0", spec, keys0);
		emitKeys(out, "JAVAKEY1", spec, keys1);
	}

	/**
	 * The bytes {@code db.IndexField.write} actually stores in the index node, built with the
	 * production codec so the length prefix and the 64-byte truncation cannot drift from it.
	 * Falls back to the oracle bytes if the schema key is not an {@code IndexField}.
	 */
	private static byte[] storedKey(Field prototype, Field value, Field pk, byte[] fallback) {
		if (!(prototype instanceof IndexField)) {
			return fallback;
		}
		try {
			IndexField indexField = ((IndexField) prototype).newIndexField(value, pk);
			byte[] bytes = new byte[indexField.length()];
			indexField.write(new BinaryDataBuffer(bytes), 0);
			return bytes;
		}
		catch (IOException | RuntimeException e) {
			return fallback;
		}
	}

	private static byte[] concat(byte[] first, byte[] second) {
		byte[] out = new byte[first.length + second.length];
		System.arraycopy(first, 0, out, 0, first.length);
		System.arraycopy(second, 0, out, first.length, second.length);
		return out;
	}

	private static long fnv(long state, byte[] bytes) {
		for (byte b : bytes) {
			state ^= b & 0xffL;
			state *= FNV_PRIME;
		}
		return state;
	}

	private static void emitKeys(List<String> out, String tag, String spec, List<byte[]> keys) {
		for (int i = 0; i < keys.size(); i++) {
			out.add(tag + "\t" + spec + "\t" + i + "\t" + hex(keys.get(i)));
		}
	}

	private static String hex(byte[] bytes) {
		StringBuilder text = new StringBuilder(bytes.length * 2);
		for (byte b : bytes) {
			text.append(Character.forDigit((b >> 4) & 0xf, 16));
			text.append(Character.forDigit(b & 0xf, 16));
		}
		return text.toString();
	}

	private static String hexCsv(byte[] bytes) {
		if (bytes == null || bytes.length == 0) {
			return "-";
		}
		StringBuilder text = new StringBuilder(bytes.length * 3);
		for (int i = 0; i < bytes.length; i++) {
			if (i > 0) {
				text.append(',');
			}
			text.append(Character.forDigit((bytes[i] >> 4) & 0xf, 16));
			text.append(Character.forDigit(bytes[i] & 0xf, 16));
		}
		return text.toString();
	}

	private static String envOrDefault(String name, String fallback) {
		String value = System.getenv(name);
		return value == null || value.isBlank() ? fallback : value;
	}
}
