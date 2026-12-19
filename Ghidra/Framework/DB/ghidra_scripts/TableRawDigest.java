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
// Digests the index keys of named tables, so the Rust reader can be compared against the
// Java B+ tree on real databases.
//
// Args: table names (comma separated, spaces allowed inside a name), plus an optional
// `keys<n>` token that prints the first n index keys in hex, plus an optional
// `storedkeys` token that serializes each key the way `db.IndexField.write` stores it --
// 4-byte big-endian length prefix of a variable-length value, the (possibly truncated)
// value, then the 8-byte primary key. The key is built by constructing a production
// `db.IndexField` from the row's (indexedValue, primaryKey) and calling its production
// `length()`/`write()`; the `IndexField` constructor applies the 64-byte truncation, so
// the script does not re-implement the layout. Do not use `Table.indexFieldIterator(int)`:
// it is the unique-index value iterator and throws `UnsupportedOperationException` for a
// variable-length indexed column (`FieldIndexTable$IndexFieldIterator:512-515`).
// Without `storedkeys` the historical composition
// `getBinaryData(value) + getBinaryData(primaryKey)` is used unchanged, so the LS-4/A12
// oracles stay reproducible with this same tool.
//
// In `storedkeys` mode the script also prints a final `RESULT: PASS|FAIL` line. A requested
// table that does not exist in this import (e.g. a per-address big-reference list) is
// reported as `ABSENT <name>` and counted in `absent=`, not treated as an error; a table
// that exists but has no indexed column, or a real read/reflection/write failure, is an
// error. PASS requires `errors=0` and a digest for every indexed column of every table that
// does exist. Callers must gate on `RESULT: PASS` because analyzeHeadless can exit 0 even
// when a script throws.
//
// Output: DIGEST <name>#<indexedColumn> count=<n> keyfnv=<hex16> bodyfnv=<hex16>
//
// keyfnv is FNV-1a 64 over every index key as bytes, in index order: the bytes of the
// indexed column value followed by the bytes of the primary key, which is what
// db.IndexField stores as the backing table key. bodyfnv is the FNV offset basis because an
// index backing table has no columns and therefore an empty body.
//
// The keys come from the public Table API:
//   getIndexedColumns()            which schema columns have a secondary index
//   indexIterator(column)          records in index order
//   DBRecord.getFieldValue(col)    the indexed value
//   DBRecord.getKeyField()         the primary key
// `indexFieldIterator(column)` is deliberately not used: it rejects variable-length
// indexed columns (FieldIndexTable.java:512-515), which is exactly the 0x34 table class
// this digest has to cover.
// Index backing tables are never routed to the native backend (Table.selectNativeStorage
// returns early for tableRecord.getIndexedColumn() >= 0), so this is the Java tree reading
// the pages the Rust reader claims to read.
//
// Empty tables are printed with count=0; the caller must drop them because a zero-row table
// proves nothing about a reader.

import java.lang.reflect.Constructor;
import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.List;

import db.DBHandle;
import db.DBRecord;
import db.Field;
import db.RecordIterator;
import db.Table;
import db.buffers.DataBuffer;
import ghidra.app.script.GhidraScript;

public class TableRawDigest extends GhidraScript {

	private static final long FNV_OFFSET = 0xcbf29ce484222325L;
	private static final long FNV_PRIME = 0x100000001b3L;

	private static long fnv(long state, byte[] bytes, int length) {
		for (int i = 0; i < length; i++) {
			state ^= bytes[i] & 0xffL;
			state *= FNV_PRIME;
		}
		return state;
	}

	/**
	 * One composite index key: the indexed column's bytes followed by the primary key's
	 * bytes, which is what {@code db.IndexField} stores as the backing table key (and what
	 * its {@code getBinaryData()} returns).
	 * <p>
	 * The records come from {@code Table.indexIterator(column)}, so they arrive in index
	 * order. Neither {@code indexKeyIterator} nor {@code IndexTable.indexIterator} can be
	 * used here: the first yields primary keys only, the second only the indexed column
	 * value.
	 */
	private static byte[] indexKey(DBRecord rec, int column) {
		byte[] indexed = rec.getFieldValue(column).getBinaryData();
		byte[] primaryKey = rec.getKeyField().getBinaryData();
		byte[] bytes = new byte[indexed.length + primaryKey.length];
		System.arraycopy(indexed, 0, bytes, 0, indexed.length);
		System.arraycopy(primaryKey, 0, bytes, indexed.length, primaryKey.length);
		return bytes;
	}

	private static String hex(byte[] bytes) {
		StringBuilder text = new StringBuilder(bytes.length * 2);
		for (byte b : bytes) {
			text.append(Character.forDigit((b >> 4) & 0xf, 16));
			text.append(Character.forDigit(b & 0xf, 16));
		}
		return text.toString();
	}

	/**
	 * A {@link DataBuffer} over a caller-owned array. The protected array constructor is
	 * reachable from a subclass, which keeps the buffer allocation out of reflection; only
	 * the two package-private {@link Field} methods need it.
	 */
	private static final class ArrayBuffer extends DataBuffer {
		ArrayBuffer(byte[] data) {
			super(data);
		}
	}

	private static Constructor<?> indexFieldConstructor;
	private static Method lengthMethod;
	private static Method writeMethod;

	/**
	 * The bytes {@code db.IndexField.write} stores for one index key: the 4-byte big-endian
	 * length prefix of a variable-length value, the (possibly truncated) value, then the
	 * 8-byte primary key. The key is a fresh production {@code db.IndexField} built from the
	 * row's indexed value and primary key -- its constructor applies the 64-byte truncation
	 * exactly like the writer, and its {@code length()} matches the encoded size. Only the
	 * package-private constructor and {@code length}/{@code write} need reflection; the
	 * layout itself is never duplicated here.
	 *
	 * <p>Constructing a plain {@code IndexField} (rather than reading a prototype from the
	 * index schema) is byte-identical for legacy index keys too: {@code LegacyIndexField}
	 * only overrides {@code isVariableLength()}, while {@code length()} and {@code write()}
	 * are inherited from {@code IndexField}.
	 */
	private static byte[] storedKey(Field value, Field primaryKey)
			throws ReflectiveOperationException {
		if (writeMethod == null) {
			indexFieldConstructor =
				Class.forName("db.IndexField").getDeclaredConstructor(Field.class, Field.class);
			indexFieldConstructor.setAccessible(true);
			lengthMethod = Field.class.getDeclaredMethod("length");
			lengthMethod.setAccessible(true);
			writeMethod = Field.class.getDeclaredMethod("write", db.Buffer.class, int.class);
			writeMethod.setAccessible(true);
		}
		Object indexField = indexFieldConstructor.newInstance(value, primaryKey);
		int length = (int) lengthMethod.invoke(indexField);
		byte[] bytes = new byte[length];
		writeMethod.invoke(indexField, new ArrayBuffer(bytes), 0);
		return bytes;
	}

	@Override
	public void run() throws Exception {
		List<String> names = new ArrayList<>();
		int keys = 0;
		boolean storedKeys = false;
		for (String arg : getScriptArgs()) {
			// `keys<n>` prints the first n index keys in hex, for comparing bytes with a
			// reader that reports raw page keys, not just a hash of them. No '=' in the
			// token: headless splits script arguments on '=' and ','.
			if (arg.matches("keys\\d+")) {
				keys = Integer.parseInt(arg.substring(4));
				continue;
			}
			// Opt-in only: the historical composition stays the default so LS-4/A12
			// oracles can be reproduced with this same script.
			if (arg.equals("storedkeys")) {
				storedKeys = true;
				continue;
			}
			for (String name : arg.split(",")) {
				if (!name.isBlank()) {
					names.add(name.trim());
				}
			}
		}
		if (names.isEmpty()) {
			printerr("usage: TableRawDigest.java <table[,table...]> [keys<n>] [storedkeys]");
			if (storedKeys) {
				println("RESULT: FAIL tables=0 digests=0 expected=0 absent=0 errors=1");
				println("RESULT: FAIL reason=no-tables");
			}
			return;
		}
		if (storedKeys) {
			println("# storedkeys=1 encoding=db.IndexField.write");
		}
		List<String> errors = new ArrayList<>();
		int digests = 0;
		int expected = 0;
		int absent = 0;
		Object dbh = currentProgram.getClass().getMethod("getDBHandle").invoke(currentProgram);
		for (String name : names) {
			Table table = ((DBHandle) dbh).getTable(name);
			if (table == null) {
				// Not created in this import; the caller's table list is a superset. This is
				// not a read failure, but it also contributes no digest.
				println("ABSENT " + name);
				absent++;
				continue;
			}
			int[] indexed = table.getIndexedColumns();
			if (indexed.length == 0) {
				println("NOINDEX " + name);
				errors.add(name + ": no indexed columns");
				continue;
			}
			expected += indexed.length;
			for (int column : indexed) {
				try {
					long keyFnv = FNV_OFFSET;
					int count = 0;
					int shown = 0;
					RecordIterator it = table.indexIterator(column);
					while (it.hasNext()) {
						DBRecord rec = it.next();
						byte[] bytes = storedKeys
								? storedKey(rec.getFieldValue(column), rec.getKeyField())
								: indexKey(rec, column);
						keyFnv = fnv(keyFnv, bytes, bytes.length);
						if (shown < keys) {
							println("KEY " + name + "#" + column + " " + hex(bytes));
							shown++;
						}
						count++;
					}
					println("DIGEST " + name + "#" + column + " count=" + count + " keyfnv="
							+ Long.toHexString(keyFnv) + " bodyfnv=" + Long.toHexString(FNV_OFFSET));
					digests++;
				}
				catch (Exception e) {
					// Keep going so one bad column cannot hide the rest, then fail the run.
					println("ERROR " + name + "#" + column + " " + e);
					errors.add(name + "#" + column + ": " + e);
				}
			}
		}
		if (storedKeys) {
			if (errors.isEmpty() && digests == expected && expected > 0) {
				println("RESULT: PASS tables=" + names.size() + " digests=" + digests
						+ " absent=" + absent);
			}
			else {
				println("RESULT: FAIL tables=" + names.size() + " digests=" + digests
						+ " expected=" + expected + " absent=" + absent + " errors=" + errors.size());
				for (String error : errors) {
					println("RESULT: FAIL reason=" + error);
				}
			}
		}
	}
}
