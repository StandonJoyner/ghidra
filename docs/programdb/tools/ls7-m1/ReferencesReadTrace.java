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
// LS-7 M1: deterministic return-sequence trace of the five References read entry
// points (`program.database.references`, design §3.1-§3.4 and §4.1 `M1`).
//
// The five entries are fixed by the 2026-12-22 owner ruling:
//   R2 Table.getRecord(long)              point query by row key
//   R3 AddressKeyIterator                 address-key ordered sweep (four constructor modes)
//   R4 Table.findRecords(Field,int)       the Address-column index route to `<table>#0`
//   R5 Table.iterator()                   full record order
//   R6 DBHandle.getTable(String)          dynamic-table open by name
// R1 (DbCache) is an implementation detail and R7 (dbdump) is an oracle tool, so neither
// is a read entry here. An entry that cannot reach a table family is reported
// `ABSENT reason=...`; the five are never padded with a stand-in entry.
//
// Usage (headless post script, read-only):
//   ReferencesReadTrace.java <output-dir> <table> [<table> ...]
//
// The table list is derived by the runner from `dbdump --list` and never hard-coded:
// `FROM REFS`, `TO REFS`, and every `BigRefList_<hex>` / `FromBigRefList_<hex>` the
// database actually registers (npp 1, node 7 and shell32 5 are expectations only).
// A requested table missing from the import is `present=0`; it is never folded into
// a zero-row row-equivalence claim.
//
// Shape follows tools/ls6-m1/FunctionReadTrace:
//   * line 1 (`LEG`) is the only leg-specific data line, excluded from the body FNV;
//   * `TRACE-FNV` is derived and excluded from the comparison; the runner recomputes it
//     line by line (`no_derived` / `data_only`, the latter must agree between legs);
//   * every other line must match byte for byte between the Java leg and the native leg.
//
// Null stays distinct from empty: a NULL `Ref Data` is `rd=null`, a zero-length blob is
// `rd=0`, and a NULL column is `n` inside the `c=` signature.

import java.io.BufferedWriter;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.List;
import java.util.TreeSet;

import db.DBHandle;
import db.DBLongIterator;
import db.DBRecord;
import db.Field;
import db.LongField;
import db.NativeIndexFieldIterator;
import db.RecordIterator;
import db.Schema;
import db.Table;
import ghidra.app.script.GhidraScript;
import ghidra.program.database.ProgramDB;
import ghidra.program.database.map.AddressKeyIterator;
import ghidra.program.database.map.AddressMap;
import ghidra.program.model.address.Address;

public class ReferencesReadTrace extends GhidraScript {

	private static final String FROM_TABLE = "FROM REFS";
	private static final String TO_TABLE = "TO REFS";
	// The two dynamic families are spelled out as constants: a `contains("BigRefList")`
	// match would also swallow `FromBigRefList_*` (design §6).
	private static final String TO_PREFIX = "BigRefList_";
	private static final String FROM_PREFIX = "FromBigRefList_";

	private static final long FNV_OFFSET = 0xcbf29ce484222325L;
	private static final long FNV_PRIME = 0x100000001b3L;

	private long traceFnv = FNV_OFFSET;
	private BufferedWriter out;

	@Override
	public void run() throws Exception {
		String[] args = getScriptArgs();
		if (args.length < 2) {
			throw new IllegalArgumentException(
				"usage: ReferencesReadTrace.java <output-dir> <table> [<table> ...]");
		}
		Path outDir = Paths.get(args[0]).toAbsolutePath();
		Files.createDirectories(outDir);
		List<String> names = new ArrayList<>();
		for (int i = 1; i < args.length; i++) {
			String name = args[i].trim();
			if (!name.isEmpty()) {
				names.add(name);
			}
		}
		Path outFile = outDir.resolve(safeName(currentProgram.getName()) + ".references-trace.txt");

		DBHandle handle = ((ProgramDB) currentProgram).getDBHandle();
		AddressMap addrMap = ((ProgramDB) currentProgram).getAddressMap();

		try (BufferedWriter writer = Files.newBufferedWriter(outFile, StandardCharsets.UTF_8)) {
			out = writer;
			write("LEG requested nativeBufferMgr=" + property("ghidra.db.nativeBufferMgr.enabled") +
				" nativeManaged=" + property("ghidra.db.nativeManaged.enabled") +
				" nativeTable=" + property("ghidra.db.nativeTable.enabled") +
				" nativeL2IndexRow=" + property("ghidra.db.nativeL2IndexRow.enabled") +
				" nativeReferenceRowCodec=" +
				property("ghidra.db.nativeReferenceRowCodec.enabled"));
			write("PROGRAM name=" + currentProgram.getName() + " language=" +
				currentProgram.getLanguageID() + " imageBase=" + currentProgram.getImageBase());

			int fromCount = 0;
			int toCount = 0;
			int dynamicCount = 0;
			int present = 0;
			int absent = 0;
			long rowsTotal = 0;
			long r2Total = 0;
			int idxSetDiff = 0;
			List<String> failures = new ArrayList<>();

			for (String name : names) {
				if (name.equals(FROM_TABLE)) {
					fromCount++;
				}
				else if (name.equals(TO_TABLE)) {
					toCount++;
				}
				else if (name.startsWith(TO_PREFIX) || name.startsWith(FROM_PREFIX)) {
					dynamicCount++;
				}
			}
			write("TABLES requested=" + names.size() + " from=" + fromCount + " to=" + toCount +
				" dynamic=" + dynamicCount);

			for (String name : names) {
				String tok = token(name);
				// R6: the dynamic-table open path (BigRefListV0.getTable(name)).
				Table table = handle.getTable(name);
				if (table == null) {
					absent++;
					write("R6 " + tok + " name=" + escape(name) + " present=0");
					continue;
				}
				present++;
				Schema schema = table.getSchema();
				int cols = schema.getFieldCount();
				long rows = table.getRecordCount();
				rowsTotal += rows;
				write("R6 " + tok + " name=" + escape(name) + " present=1 cols=" + cols +
					" colnames=" + joinNames(schema.getFieldNames()) + " rows=" + rows +
					" maxkey=" + hex(table.getMaxKey()));

				boolean addressKeyed = name.equals(FROM_TABLE) || name.equals(TO_TABLE);
				boolean dynamic = name.startsWith(TO_PREFIX) || name.startsWith(FROM_PREFIX);
				int refDataCol = indexOf(schema.getFieldNames(), "Ref Data");
				int refCountCol = indexOf(schema.getFieldNames(), "Number of Refs");
				int addressCol = addressColOf(table, schema);

				// R3: address-key ordered sweep. Only the two static tables are keyed by
				// AddressMap keys; a RefID-keyed dynamic table cannot be walked this way, and
				// saying so is the honest answer instead of reinterpreting RefIDs as addresses.
				if (addressKeyed) {
					long all = writeKeys("all", table, addrMap, null, null);
					long range = writeKeys("range-min-max", table, addrMap,
						currentProgram.getMinAddress(), currentProgram.getMaxAddress());
					long afterMin = writeKeys("start-min-after", table, addrMap,
						currentProgram.getMinAddress(), null);
					long beforeMax = writeKeys("start-max-before", table, addrMap,
						currentProgram.getMaxAddress(), null);
					write("R3 " + tok + " mode=summary all=" + all + " range=" + range +
						" start-min-after=" + afterMin + " start-max-before=" + beforeMax);
				}
				else {
					write("R3 " + tok + " ABSENT reason=keys-not-address-encoded");
				}
				if (name.equals(FROM_TABLE)) {
					writeExtPoint(addrMap, table, tok, refDataCol, refCountCol);
				}

				// R2: one point query per row key. FROM/TO REFS keys come from the address
				// sweep (the production lookup order); a dynamic table's keys come from its
				// own record order (RefID), which is what BigRefListV0 hands to getRecord.
				List<Long> keys = addressKeyed ? keysOf(new AddressKeyIterator(table, addrMap, true))
						: keysOf(table.iterator());
				long r2Fnv = FNV_OFFSET;
				int r2Rows = 0;
				// Two different collections on purpose: the multiset keeps duplicates (several
				// references can share one Address column value) for the IDXSET check, the
				// TreeSet is the distinct set of probe values for R4.
				List<Long> addressValues = new ArrayList<>();
				TreeSet<Long> distinctAddresses = new TreeSet<>();
				for (int i = 0; i < keys.size(); i++) {
					long key = keys.get(i);
					DBRecord record = table.getRecord(key);
					String line = "R2 " + tok + " i=" + i + " k=" + hex(key) + " " +
						rowText(record, cols, refDataCol, refCountCol, addressCol);
					write(line);
					r2Fnv = fnvString(r2Fnv, line);
					r2Rows++;
					if (dynamic && addressCol >= 0 && record != null) {
						Field value = record.getFieldValue(addressCol);
						if (value != null && !value.isNull() && value instanceof LongField) {
							long address = ((LongField) value).getLongValue();
							addressValues.add(address);
							distinctAddresses.add(address);
						}
					}
				}
				r2Total += r2Rows;
				write("R2-END " + tok + " count=" + r2Rows + " rows=" + rows +
					" delta=" + (rows - r2Rows) + " fnv=" + hex(r2Fnv));

				// R5: full record order. Aggregated per table (one line) so the per-row text
				// stays in R2 and a large corpus does not double the trace; order sensitive.
				writeIterator(table, tok, cols, refDataCol, refCountCol, addressCol);

				// R4 + index-vs-main multiset: only the big-list family has an indexed column.
				if (dynamic) {
					int diff = writeIndex(table, tok, addressCol, distinctAddresses, addressValues);
					idxSetDiff += diff;
				}
			}

			if (fromCount == 0 || toCount == 0) {
				failures.add("requested-list-incomplete");
			}
			Table from = handle.getTable(FROM_TABLE);
			Table to = handle.getTable(TO_TABLE);
			if (from == null) {
				failures.add("main-table-absent:FROM REFS");
			}
			if (to == null) {
				failures.add("main-table-absent:TO REFS");
			}

			write("TRACE-FNV " + hex(traceFnv));
			write("RESULT: " + (failures.isEmpty() ? "PASS" : "FAIL") + " tables=" + names.size() +
				" present=" + present + " absent=" + absent + " rows=" + rowsTotal +
				" r2=" + r2Total + " idxsetDiff=" + idxSetDiff +
				(failures.isEmpty() ? "" : " reason=" + String.join(",", failures)));
		}
		finally {
			out = null;
		}

		// Additional invariant (design §4.2 末段): `fallbackWarnings` must stay 0 and the
		// `#0` iterators must not add `unsupportedIterators`. Sampled in this same JVM after
		// the read entries above ran, printed to the log only so the trace text, the
		// comparison and the exit criteria stay exactly as they are.
		println("COUNTERS fallbackWarnings=" + NativeIndexFieldIterator.fallbackWarnings() +
			" servedRows=" + NativeIndexFieldIterator.servedRows() +
			" pointQueries=" + NativeIndexFieldIterator.pointQueries() +
			" maintenanceWrites=" + NativeIndexFieldIterator.maintenanceWrites() +
			" unsupportedIterators=" + NativeIndexFieldIterator.unsupportedIterators() +
			" source=NativeIndexFieldIterator(global,not-domain-attributed)");
	}

	/** R3: one AddressKeyIterator mode; returns the number of keys it produced. */
	private long writeKeys(String mode, Table table, AddressMap addrMap, Address start,
			Address end) throws Exception {
		DBLongIterator it;
		if (end == null) {
			it = start == null ? new AddressKeyIterator(table, addrMap, true)
					: new AddressKeyIterator(table, addrMap, start, mode.endsWith("after"));
		}
		else {
			it = new AddressKeyIterator(table, addrMap, start, end, null, true);
		}
		long fnv = FNV_OFFSET;
		long count = 0;
		long first = -1;
		long last = -1;
		while (it.hasNext()) {
			long key = it.next();
			if (first < 0) {
				first = key;
			}
			last = key;
			fnv = fnvString(fnv, hex(key));
			count++;
		}
		write("R3 " + token(table.getName()) + " mode=" + mode + " n=" + count +
			" first=" + hex(first) + " last=" + hex(last) + " fnv=" + hex(fnv));
		return count;
	}

	/**
	 * R2 probe for the `Address.EXT_FROM_ADDRESS` row: it is the one key in `FROM REFS`
	 * that is not in a memory block, so the address sweep above cannot reach it. The row
	 * body is read like any other (design §4.2: no special handling of that row).
	 */
	private void writeExtPoint(AddressMap addrMap, Table table, String tok,
			int refDataCol, int refCountCol) throws Exception {
		long key;
		try {
			key = addrMap.getKey(Address.EXT_FROM_ADDRESS, false);
		}
		catch (RuntimeException e) {
			// Fixed token, no message: an exception text could carry an identity hash and
			// make the two legs differ for a reason that is not a data difference.
			write("R2-EXT " + tok + " key=none reason=key-unmapped");
			return;
		}
		DBRecord record = table.getRecord(key);
		write("R2-EXT " + tok + " k=" + hex(key) + " " +
			rowText(record, table.getSchema().getFieldCount(), refDataCol, refCountCol, -1));
	}

	/** R5: aggregate over `table.iterator()`, order sensitive. */
	private void writeIterator(Table table, String tok, int cols, int refDataCol, int refCountCol,
			int addressCol) throws Exception {
		long fnv = FNV_OFFSET;
		long count = 0;
		long first = -1;
		long last = -1;
		RecordIterator it = table.iterator();
		while (it.hasNext()) {
			DBRecord record = it.next();
			long key = record.getKey();
			if (first < 0) {
				first = key;
			}
			last = key;
			fnv = fnvString(fnv, "k=" + hex(key) + " " +
				rowText(record, cols, refDataCol, refCountCol, addressCol));
			count++;
		}
		write("R5 " + tok + " count=" + count + " first=" + hex(first) + " last=" + hex(last) +
			" fnv=" + hex(fnv));
	}

	/**
	 * R4: the Address-column index route (`BigRefListV0.getRef` calls
	 * `table.findRecords(new LongField(...), ADDRESS_COL)`), plus the index-vs-main
	 * multiset check of criterion 3. Returns 1 when the multisets differ, else 0.
	 */
	private int writeIndex(Table table, String tok, int addressCol, TreeSet<Long> distinctValues,
			List<Long> rowValues) throws Exception {
		if (addressCol < 0) {
			write("R4 " + tok + " ABSENT reason=no-indexed-column");
			return 0;
		}
		long fnv = FNV_OFFSET;
		long entries = 0;
		int errors = 0;
		for (long value : distinctValues) {
			String line;
			try {
				Field[] keys = table.findRecords(new LongField(value), addressCol);
				List<String> ids = new ArrayList<>();
				for (Field key : keys) {
					ids.add(keyBinary(key));
				}
				ids.sort(null);
				entries += ids.size();
				line = "R4 " + tok + " a=" + hex(value) + " n=" + ids.size() +
					" ids=" + hex(fnvString(FNV_OFFSET, String.join(",", ids)));
			}
			catch (Exception e) {
				errors++;
				line = "R4 " + tok + " a=" + hex(value) + " ERROR read-failed";
			}
			write(line);
			fnv = fnvString(fnv, line);
		}
		// Negative probe: one past the largest Address value cannot be present, so a
		// non-empty answer would mean the index answers for values it does not hold.
		if (!distinctValues.isEmpty()) {
			long last = distinctValues.last();
			if (last != Long.MAX_VALUE) {
				Field[] keys = table.findRecords(new LongField(last + 1), addressCol);
				String line = "R4-NEG " + tok + " a=" + hex(last + 1) + " n=" + keys.length;
				write(line);
				fnv = fnvString(fnv, line);
			}
		}
		write("R4-END " + tok + " col=" + addressCol + " distinct=" + distinctValues.size() +
			" entries=" + entries + " errors=" + errors + " fnv=" + hex(fnv));

		// Criterion 3: index key multiset == main table's Address column multiset. Both
		// sides keep duplicates: several references may share one Address value.
		List<String> indexValues = new ArrayList<>();
		RecordIterator it = table.indexIterator(addressCol);
		while (it.hasNext()) {
			DBRecord record = it.next();
			Field value = record.getFieldValue(addressCol);
			indexValues.add(value == null || value.isNull() ? "null" : keyBinary(value));
		}
		List<String> mainText = new ArrayList<>();
		for (long value : rowValues) {
			mainText.add(keyBinary(new LongField(value)));
		}
		indexValues.sort(null);
		mainText.sort(null);
		boolean equal = indexValues.equals(mainText);
		write("IDXSET " + tok + " col=" + addressCol + " index=" + indexValues.size() +
			" main=" + mainText.size() + " equal=" + (equal ? 1 : 0));
		return equal ? 0 : 1;
	}

	/** Canonical row text: key-independent part shared by R2 and R5. */
	private static String rowText(DBRecord record, int cols, int refDataCol, int refCountCol,
			int addressCol) {
		if (record == null) {
			return "missing";
		}
		StringBuilder text = new StringBuilder();
		text.append("b=").append(hex(bodyFnv(record, cols)));
		text.append(" c=").append(columnSignature(record, cols));
		if (refDataCol >= 0) {
			byte[] blob = record.getBinaryData(refDataCol);
			// NULL is the big-list sentinel; a zero-length blob is a different value and is
			// never folded into it (design §0 fact 2, §5.2 risk 1).
			text.append(" rd=").append(blob == null ? "null" : Integer.toString(blob.length));
		}
		if (refCountCol >= 0) {
			Field field = record.getFieldValue(refCountCol);
			text.append(" nr=").append(field == null || field.isNull() ? "null"
					: Integer.toString(record.getIntValue(refCountCol)));
		}
		if (addressCol >= 0) {
			Field field = record.getFieldValue(addressCol);
			text.append(" a=").append(field == null || field.isNull() ? "null"
					: hex(((LongField) field).getLongValue()));
		}
		return text.toString();
	}

	/** FNV over every column value exactly as `TableDigest.java` hashes a body. */
	private static long bodyFnv(DBRecord record, int cols) {
		long fnv = FNV_OFFSET;
		for (int i = 0; i < cols; i++) {
			byte[] value = record.getBinaryData(i);
			if (value == null) {
				fnv = fnvInt(fnv, -1);
			}
			else {
				fnv = fnvInt(fnv, value.length);
				for (byte b : value) {
					fnv = fnvByte(fnv, b);
				}
			}
		}
		return fnv;
	}

	/** Per-column length signature; `n` marks a NULL column so null != empty. */
	private static String columnSignature(DBRecord record, int cols) {
		StringBuilder text = new StringBuilder();
		for (int i = 0; i < cols; i++) {
			if (i > 0) {
				text.append(',');
			}
			byte[] value = record.getBinaryData(i);
			text.append(value == null ? "n" : Integer.toString(value.length));
		}
		return text.toString();
	}

	private static List<Long> keysOf(DBLongIterator it) throws Exception {
		List<Long> keys = new ArrayList<>();
		while (it.hasNext()) {
			keys.add(it.next());
		}
		return keys;
	}

	private static List<Long> keysOf(RecordIterator it) throws Exception {
		List<Long> keys = new ArrayList<>();
		while (it.hasNext()) {
			keys.add(it.next().getKey());
		}
		return keys;
	}

	/** The indexed Address column, derived from the schema; -1 when there is none. */
	private static int addressColOf(Table table, Schema schema) {
		String[] names = schema.getFieldNames();
		int byName = indexOf(names, "Address");
		for (int column : table.getIndexedColumns()) {
			if (column == byName) {
				return column;
			}
		}
		int[] indexed = table.getIndexedColumns();
		return indexed.length > 0 ? indexed[0] : -1;
	}

	private static int indexOf(String[] names, String wanted) {
		for (int i = 0; i < names.length; i++) {
			if (names[i].equals(wanted)) {
				return i;
			}
		}
		return -1;
	}

	private static String property(String name) {
		return Boolean.toString(Boolean.parseBoolean(System.getProperty(name, "false").trim()));
	}

	private static String safeName(String name) {
		return name.replaceAll("[^A-Za-z0-9._-]", "_");
	}

	private static String token(String name) {
		return name.replaceAll("[^A-Za-z0-9]", "_");
	}

	private static String joinNames(String[] names) {
		StringBuilder text = new StringBuilder();
		for (int i = 0; i < names.length; i++) {
			if (i > 0) {
				text.append('|');
			}
			text.append(names[i].replace(' ', '_'));
		}
		return text.toString();
	}

	private static String hex(long value) {
		return String.format("%016x", value);
	}

	private static String keyBinary(Field field) {
		byte[] bytes = field.getBinaryData();
		if (bytes == null) {
			return "null";
		}
		StringBuilder text = new StringBuilder(bytes.length * 2);
		for (byte b : bytes) {
			text.append(Character.forDigit((b >> 4) & 0xf, 16));
			text.append(Character.forDigit(b & 0xf, 16));
		}
		return text.toString();
	}

	private static String escape(String value) {
		if (value == null) {
			return "null";
		}
		StringBuilder escaped = new StringBuilder("\"");
		for (int i = 0; i < value.length(); i++) {
			char c = value.charAt(i);
			switch (c) {
				case '\\' -> escaped.append("\\\\");
				case '"' -> escaped.append("\\\"");
				case '\n' -> escaped.append("\\n");
				case '\r' -> escaped.append("\\r");
				case '\t' -> escaped.append("\\t");
				default -> {
					if (c < 0x20 || c > 0x7e) {
						escaped.append(String.format("\\u%04x", (int) c));
					}
					else {
						escaped.append(c);
					}
				}
			}
		}
		return escaped.append('"').toString();
	}

	private void write(String line) throws Exception {
		out.write(line);
		out.write('\n');
		// LEG records the switch set, the one line the legs are allowed to differ in;
		// leaving it out lets both legs print the same TRACE-FNV.
		if (line.startsWith("RESULT") || line.startsWith("TRACE-FNV") || line.startsWith("LEG")) {
			return;
		}
		traceFnv = fnvString(traceFnv, line);
	}

	private static long fnvInt(long state, int value) {
		state = fnvByte(state, (byte) (value >>> 24));
		state = fnvByte(state, (byte) (value >>> 16));
		state = fnvByte(state, (byte) (value >>> 8));
		return fnvByte(state, (byte) value);
	}

	private static long fnvByte(long state, byte value) {
		state ^= value & 0xffL;
		return state * FNV_PRIME;
	}

	private static long fnvString(long state, String text) {
		for (byte value : text.getBytes(StandardCharsets.UTF_8)) {
			state = fnvByte(state, value);
		}
		state ^= '\n';
		return state * FNV_PRIME;
	}
}
