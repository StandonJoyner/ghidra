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
// LS-5d M1: deterministic return-sequence trace of the four Settings read entry
// points (`program.database.data`, design §3.6, §4.1 `M1`, §4.2 criteria C2(b)).
//
// The four entries are fixed by the design (§3.6, "Table 级只读入口为 4 个"):
//   R1 Table.findRecords(Field,int)  index point query, main table column 0 -> `<table>#0`
//   R2 Table.getRecord(long)         point read by row key
//   R3 Table.iterator()              full record order
//   R4 Table.indexIterator(int,Field,Field,boolean)  index range, column 0 -> `<table>#0`
// `Table.indexKeyIterator` (delete path, M2) is not an entry, and `dbdump` is the
// oracle tool, not a Java entry (design §3.6, "不计入口").
//
// Line grammar is the existing one (DA230 §七, DA231 §六; tools/ls7-m1/ReferencesReadTrace):
//   * `LEG` is the only leg-specific data line and is excluded from the body FNV;
//   * `TRACE-FNV` is derived and excluded; the runner recomputes it line by line;
//   * every other data line is compared byte for byte.
// This slice adds exactly three columns per the 2026-12-24 owner ruling:
//   `table`  one of the four tables, or `<main table>#0` for the two index-backed
//            entries (R1/R4) that read through the `#0` index sibling;
//   `entry`  R1..R4 (the design's §3.6 labels, not the LS-6/LS-7 numbering);
//   `caller` `migrated` for the read path M2 will re-route, `nonMigrated.<name>`
//            for the surfaces the ruling keeps out of `rowReads` (delete path,
//            `initNameMaps`, `addAllValues`).
// No new FNV and no new assertion: the FNV-1a 64 helpers, `b=` body hash and `c=`
// column signature are copied from `tools/ls7-m1/ReferencesReadTrace.java`.
//
// Usage (read-only, no Program/headless required; opens the stored `.gbf` directly):
//   java SettingsReadTrace <db-file> <output-dir>
//
// `db-file` is the `.gbf` of a program database (the M0 baseline stores under
// `/home/trae/ls5d-m0-evidence/20261224-{npp,node}/.../store/db.1.gbf`).
// Tables are addressed by their exact names; a missing table is `ABSENT` and is
// never folded into a zero-row answer (design §4.2 criterion 1).

import java.io.BufferedWriter;
import java.io.File;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.TreeSet;

import db.DBHandle;
import db.DBRecord;
import db.Field;
import db.LongField;
import db.RecordIterator;
import db.Table;

public class SettingsReadTrace {

	private static final String SETTINGS = "Default Settings";
	private static final String SETTINGS_NAMES = "Default Settings Names";
	private static final String INSTANCE_SETTINGS = "Instance Settings";
	private static final String INSTANCE_SETTINGS_NAMES = "Instance Settings Names";

	private static final String[] TABLES =
		{ SETTINGS, SETTINGS_NAMES, INSTANCE_SETTINGS, INSTANCE_SETTINGS_NAMES };

	private static final int ASSOCIATION_COL = 0;

	private static final long FNV_OFFSET = 0xcbf29ce484222325L;
	private static final long FNV_PRIME = 0x100000001b3L;

	private long traceFnv = FNV_OFFSET;
	private BufferedWriter out;
	private final Map<String, Integer> lineCounts = new LinkedHashMap<>();

	public static void main(String[] args) throws Exception {
		if (args.length < 2) {
			throw new IllegalArgumentException(
				"usage: SettingsReadTrace <db-file> <output-dir>");
		}
		new SettingsReadTrace().run(new File(args[0]), Paths.get(args[1]).toAbsolutePath());
	}

	private void run(File dbFile, Path outDir) throws Exception {
		if (!dbFile.isFile()) {
			throw new IllegalArgumentException("no such database file: " + dbFile);
		}
		Files.createDirectories(outDir);
		Path outFile = outDir.resolve("read-trace.txt");
		DBHandle handle = new DBHandle(dbFile);
		try (BufferedWriter writer = Files.newBufferedWriter(outFile, StandardCharsets.UTF_8)) {
			out = writer;
			write("LEG requested nativeBufferMgr=" + property("ghidra.db.nativeBufferMgr.enabled") +
				" nativeManaged=" + property("ghidra.db.nativeManaged.enabled") +
				" nativeTable=" + property("ghidra.db.nativeTable.enabled") +
				" nativeL2IndexRow=" + property("ghidra.db.nativeL2IndexRow.enabled") +
				" nativeSettingsRowCodec=" +
				property("ghidra.db.nativeSettingsRowCodec.enabled"));

			int present = 0;
			int absent = 0;
			List<String> failures = new ArrayList<>();
			for (String name : TABLES) {
				Table table = handle.getTable(name);
				if (table == null) {
					absent++;
					writeAbsent(name, "table-absent");
					failures.add("table-absent:" + name);
					continue;
				}
				present++;
				traceTable(table, name);
			}

			write("TRACE-FNV " + hex(traceFnv));
			write("RESULT: " + (failures.isEmpty() ? "PASS" : "FAIL") + " tables=" + TABLES.length +
				" present=" + present + " absent=" + absent +
				(failures.isEmpty() ? "" : " reason=" + String.join(",", failures)));
		}
		finally {
			out = null;
			handle.close();
		}
		printSummary();
	}

	private void traceTable(Table table, String name) throws Exception {
		boolean nameTable = name.endsWith(" Names");
		// R2/R3 read the rows of the named table; R1/R4 go through the `#0` index sibling.
		String indexToken = name.replace(' ', '_') + "#0";
		String rowToken = name.replace(' ', '_');

		if (nameTable) {
			// The name table has one column and no index, so R1/R4 cannot reach it
			// (design §3.3: the name tables have no `#0`).
			write("R1 " + rowToken + " caller=migrated ABSENT reason=no-indexed-column");
			write("R4 " + rowToken + " caller=migrated ABSENT reason=no-indexed-column");
			// No production `getRecord(long)` reaches a name row: `initNameMaps` builds
			// the in-memory maps by iterating, and every later read is memory-only.
			write("R2 " + rowToken + " caller=migrated ABSENT reason=no-production-caller");
			writeIterator(table, rowToken, "nonMigrated.initNameMaps");
			return;
		}

		List<Long> keys = keysOf(table.iterator());
		long rows = table.getRecordCount();

		// R2: one point query per row key, in primary-key order (R3's order).
		long r2Fnv = FNV_OFFSET;
		int r2Rows = 0;
		TreeSet<Long> associations = new TreeSet<>();
		for (int i = 0; i < keys.size(); i++) {
			long key = keys.get(i);
			DBRecord record = table.getRecord(key);
			String line = "R2 " + rowToken + " caller=migrated i=" + i + " k=" + hex(key) + " " +
				rowText(record, table.getSchema().getFieldCount());
			write(line);
			r2Fnv = fnvString(r2Fnv, line);
			r2Rows++;
			if (record != null) {
				associations.add(record.getLongValue(ASSOCIATION_COL));
			}
		}
		write("R2-END " + rowToken + " caller=migrated count=" + r2Rows + " rows=" + rows +
			" delta=" + (rows - r2Rows) + " fnv=" + hex(r2Fnv));

		// R1: one index point query per distinct AssociationID value; the sequence is the
		// returned primary-key array (order is not a criterion, so the ids digest sorts).
		long r1Fnv = FNV_OFFSET;
		long r1Entries = 0;
		int r1Errors = 0;
		for (long association : associations) {
			String line;
			try {
				Field[] hits = table.findRecords(new LongField(association), ASSOCIATION_COL);
				List<String> ids = new ArrayList<>();
				for (Field hit : hits) {
					ids.add(keyBinary(hit));
				}
				ids.sort(null);
				r1Entries += ids.size();
				line = "R1 " + indexToken + " caller=migrated a=" + hex(association) + " n=" +
					ids.size() + " ids=" + hex(fnvString(FNV_OFFSET, String.join(",", ids)));
			}
			catch (Exception e) {
				r1Errors++;
				line = "R1 " + indexToken + " caller=migrated a=" + hex(association) +
					" ERROR read-failed";
			}
			write(line);
			r1Fnv = fnvString(r1Fnv, line);
		}
		write("R1-END " + indexToken + " caller=migrated col=" + ASSOCIATION_COL + " distinct=" +
			associations.size() + " entries=" + r1Entries + " errors=" + r1Errors + " fnv=" +
			hex(r1Fnv));

		// R3: the adapter read entry (`getRecords()`), then the surfaces the ruling keeps
		// out of `rowReads`. Both walk the same iterator; the label is the difference.
		writeIterator(table, rowToken, "migrated");
		writeIterator(table, rowToken, "nonMigrated.addAllValues");

		// R4: the index range `[Long.MIN_VALUE, Long.MAX_VALUE]`, atStart=true, column 0.
		long r4Fnv = FNV_OFFSET;
		long r4Count = 0;
		long first = -1;
		long last = -1;
		RecordIterator it = table.indexIterator(ASSOCIATION_COL, new LongField(Long.MIN_VALUE),
			new LongField(Long.MAX_VALUE), true);
		while (it.hasNext()) {
			DBRecord record = it.next();
			long key = record.getKey();
			if (first < 0) {
				first = key;
			}
			last = key;
			r4Fnv = fnvString(r4Fnv, "k=" + hex(key) + " " +
				rowText(record, table.getSchema().getFieldCount()));
			r4Count++;
		}
		write("R4 " + indexToken + " caller=migrated count=" + r4Count + " first=" + hex(first) +
			" last=" + hex(last) + " fnv=" + hex(r4Fnv));
	}

	private void writeAbsent(String name, String reason) throws Exception {
		String token = name.replace(' ', '_');
		write("R1 " + token + " caller=migrated ABSENT reason=" + reason);
		write("R2 " + token + " caller=migrated ABSENT reason=" + reason);
		write("R3 " + token + " caller=migrated ABSENT reason=" + reason);
		write("R4 " + token + " caller=migrated ABSENT reason=" + reason);
	}

	/** R3: aggregate over `table.iterator()`, order sensitive (LS-7 `R5` grammar). */
	private void writeIterator(Table table, String token, String caller) throws Exception {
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
				rowText(record, table.getSchema().getFieldCount()));
			count++;
		}
		write("R3 " + token + " caller=" + caller + " count=" + count + " first=" + hex(first) +
			" last=" + hex(last) + " fnv=" + hex(fnv));
	}

	/** Canonical row text: key-independent part shared by R2, R3 and R4. */
	private static String rowText(DBRecord record, int cols) {
		if (record == null) {
			return "missing";
		}
		return "b=" + hex(bodyFnv(record, cols)) + " c=" + columnSignature(record, cols);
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

	private static List<Long> keysOf(RecordIterator it) throws Exception {
		List<Long> keys = new ArrayList<>();
		while (it.hasNext()) {
			keys.add(it.next().getKey());
		}
		return keys;
	}

	private static String property(String name) {
		return Boolean.toString(Boolean.parseBoolean(System.getProperty(name, "false").trim()));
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

	private void count(String entry) {
		lineCounts.merge(entry, 1, Integer::sum);
	}

	private void write(String line) throws Exception {
		out.write(line);
		out.write('\n');
		// LEG records the switch set, the one line that may differ between legs;
		// RESULT and the derived TRACE-FNV are excluded like in LS-6/LS-7.
		if (line.startsWith("RESULT") || line.startsWith("TRACE-FNV") || line.startsWith("LEG")) {
			return;
		}
		count(line.substring(0, line.indexOf(' ')));
		traceFnv = fnvString(traceFnv, line);
	}

	/** Per-table/per-entry line counts go to the log only, never into the trace. */
	private void printSummary() {
		for (Map.Entry<String, Integer> entry : lineCounts.entrySet()) {
			System.out.println("SUMMARY entry=" + entry.getKey() + " lines=" + entry.getValue());
		}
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
