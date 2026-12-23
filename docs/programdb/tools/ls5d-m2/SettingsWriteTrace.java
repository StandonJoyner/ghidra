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
// LS-5d M2: deterministic trace of the Settings write/delete entry points
// (`program.database.data`, design §4.1 `M2`, §4.2).
//
// The design only numbers the four read entries (R1-R4, §3.6); it defines no
// write-entry labels. This probe therefore uses its own W-numbering and says so
// (see README "写入口编号不是 design 编号"):
//   W1 createSettingsRecord(long,String,String,long)      insert row, interns the name on a miss
//   W2 updateSettingsRecord(DBRecord)                     whole-record rewrite
//   W3 updateSettingsRecord(long,String,String,long)      value update, create on a miss
//   W4 removeSettingsRecord(long)                         delete by row key
//   W5 removeSettingsRecord(long,String)                  delete by association + name
//   W6 removeAllSettingsRecords(long)                     bulk clear
//   W7 delete(long,long,TaskMonitor)                      range delete through the #0 index
//   W8 name-table intern row (written inside assignNameIndexValue; observed, not called)
// State probes: WS main table, WN name table, WI `<main>#0` index sibling.
//
// Line grammar copies tools/ls5d-m1/SettingsReadTrace.java: `LEG` first (switch
// set, excluded from the body FNV), `TRACE-FNV` derived and excluded, `RESULT`
// last; every other data line is compared byte for byte. The three columns are
// the M1 ones (`table` / `entry` / `caller`); `caller=migrated` marks the write
// surfaces the M2 counters watch, `nonMigrated.*` the ones they do not.
//
// The leg is writable, so the probe copies the corpus `.gbf` into
// `<out-dir>/work/` first and never touches the source database. `DBHandle.save`
// / `saveAs` are not used (design §4.3: a plain LocalBufferFile cannot save, and
// durability/digest evidence is `C3`/`C5`, not this trace).
//
// Usage:
//   java ghidra.program.database.data.SettingsWriteTrace <db-file> <output-dir>

package ghidra.program.database.data;

import java.io.BufferedWriter;
import java.io.File;
import java.lang.reflect.Method;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.nio.file.StandardCopyOption;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

import db.*;
import db.buffers.LocalBufferFile;
import ghidra.util.task.TaskMonitor;

public class SettingsWriteTrace {

	private static final String SETTINGS = "Default Settings";
	private static final String INSTANCE_SETTINGS = "Instance Settings";

	// The trace drives the two main tables; each one's ` Names` sibling is observed
	// through the same handle (it has no write entry of its own: interning happens
	// inside the main table's create path, design §1.2 K2).
	private static final String[] MAIN_TABLES = { SETTINGS, INSTANCE_SETTINGS };

	private static final int ASSOCIATION_COL = 0;

	// Fixed, corpus-independent association keys ("LS5DM2" in ASCII, plus 1..4).
	// They cannot collide with datatype ids or with address keys of the corpora.
	private static final long ASSOC_BASE = 0x4c5335444d320000L;
	private static final long A1 = ASSOC_BASE + 1;
	private static final long A2 = ASSOC_BASE + 2;
	private static final long A3 = ASSOC_BASE + 3;
	private static final long A4 = ASSOC_BASE + 4;

	private static final String NAME_ALPHA = "LS5D-M2-ALPHA";
	private static final String NAME_BETA = "LS5D-M2-BETA";
	private static final String NAME_GAMMA = "LS5D-M2-GAMMA";

	private static final long FNV_OFFSET = 0xcbf29ce484222325L;
	private static final long FNV_PRIME = 0x100000001b3L;

	private long traceFnv = FNV_OFFSET;
	private BufferedWriter out;
	private long dataLines = 0;
	private long errors = 0;
	private final Map<String, Integer> lineCounts = new LinkedHashMap<>();

	public static void main(String[] args) throws Exception {
		if (args.length < 2) {
			throw new IllegalArgumentException(
				"usage: SettingsWriteTrace <db-file> <output-dir>");
		}
		new SettingsWriteTrace().run(new File(args[0]), Paths.get(args[1]).toAbsolutePath());
	}

	private void run(File dbFile, Path outDir) throws Exception {
		if (!dbFile.isFile()) {
			throw new IllegalArgumentException("no such database file: " + dbFile);
		}
		Path work = outDir.resolve("work");
		Files.createDirectories(work);
		Path copy = work.resolve(dbFile.getName());
		Files.copy(dbFile.toPath(), copy, StandardCopyOption.REPLACE_EXISTING);

		LocalBufferFile bufferFile = new LocalBufferFile(copy.toFile(), false);
		DBHandle handle = new DBHandle(bufferFile);
		long tx = handle.startTransaction();
		try (BufferedWriter writer =
			Files.newBufferedWriter(outDir.resolve("write-trace.txt"), StandardCharsets.UTF_8)) {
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
			for (String name : MAIN_TABLES) {
				Table main = handle.getTable(name);
				Table names = handle.getTable(name + " Names");
				if (main == null || names == null) {
					absent += 2;
					writeAbsent(name, main == null ? "table-absent" : "name-table-absent");
					failures.add("table-absent:" + name);
					continue;
				}
				present += 2;
				try {
					traceTable(handle, name);
				}
				catch (Exception e) {
					errors++;
					write("ERR " + name.replace(' ', '_') + " caller=migrated " +
						e.getClass().getSimpleName() + " " + oneLine(e.getMessage()));
					failures.add("trace-failed:" + name);
				}
			}

			write("TRACE-FNV " + hex(traceFnv));
			write("RESULT: " + (failures.isEmpty() ? "PASS" : "FAIL") + " tables=" +
				(MAIN_TABLES.length * 2) + " present=" + present + " absent=" + absent +
				" entries=" + dataLines + " errors=" + errors +
				(failures.isEmpty() ? "" : " reason=" + String.join(",", failures)));
		}
		finally {
			out = null;
			handle.endTransaction(tx, true);
			handle.close();
		}
		printSummary();
	}

	private void traceTable(DBHandle handle, String name) throws Exception {
		Table main = handle.getTable(name);
		Table names = handle.getTable(name + " Names");
		SettingsDBAdapterV1 adapter = new SettingsDBAdapterV1(name, handle, false);

		String rowToken = name.replace(' ', '_');
		String nameToken = (name + " Names").replace(' ', '_');
		String indexToken = rowToken + "#0";
		int mainCols = main.getSchema().getFieldCount();

		// ---- W1: insert, name intern on a miss (name index 1 for the first name) ----
		Set<Long> nameKeys = nameKeys(names);
		DBRecord alpha = adapter.createSettingsRecord(A1, NAME_ALPHA, "  padded value  ", 0);
		writeRow("W1", rowToken, "nonMigrated.createSettingsRecord", alpha, "a=" + hex(A1) +
			" n=" + NAME_ALPHA + " k=" + hex(alpha == null ? -1 : alpha.getKey()), mainCols);
		counters("W1.alpha");
		writeNewNames("W8", nameToken, names, nameKeys, "after=" + NAME_ALPHA);

		nameKeys = nameKeys(names);
		DBRecord beta = adapter.createSettingsRecord(A1, NAME_BETA, null, -1);
		writeRow("W1", rowToken, "nonMigrated.createSettingsRecord", beta, "a=" + hex(A1) +
			" n=" + NAME_BETA + " k=" + hex(beta == null ? -1 : beta.getKey()), mainCols);
		counters("W1.beta");
		writeNewNames("W8", nameToken, names, nameKeys, "after=" + NAME_BETA);

		nameKeys = nameKeys(names);
		DBRecord cross = adapter.createSettingsRecord(A2, NAME_ALPHA, "", Long.MIN_VALUE);
		writeRow("W1", rowToken, "nonMigrated.createSettingsRecord", cross, "a=" + hex(A2) +
			" n=" + NAME_ALPHA + " k=" + hex(cross == null ? -1 : cross.getKey()), mainCols);
		counters("W1.cross");
		// No new name row: the same name across two associations reuses one index (K2).
		writeNewNames("W8", nameToken, names, nameKeys, "after=" + NAME_ALPHA + "@cross");

		// Index maintenance write evidence: the #0 sibling already serves the new rows.
		writeIndex("WI", indexToken, main, "after-create", A1, A2, A3, A4);

		// ---- W2: whole-record rewrite (Long.MIN_VALUE) ----
		DBRecord loaded = adapter.getSettingsRecord(alpha.getKey());
		loaded.setLongValue(SettingsDBAdapterV1.V1_SETTINGS_LONG_VALUE_COL, Long.MIN_VALUE);
		adapter.updateSettingsRecord(loaded);
		writeRow("W2", rowToken, "nonMigrated.updateSettingsRecord(DBRecord)",
			adapter.getSettingsRecord(alpha.getKey()), "k=" + hex(alpha.getKey()), mainCols);
		counters("W2");

		// ---- W3: value update (trim) and create-on-miss (blank -> null) ----
		DBRecord trimmed = adapter.updateSettingsRecord(A1, NAME_ALPHA, "  trimmed  ", 7);
		writeRow("W3", rowToken, "nonMigrated.updateSettingsRecord(4)", trimmed,
			"a=" + hex(A1) + " n=" + NAME_ALPHA + " k=" +
				hex(trimmed == null ? -1 : trimmed.getKey()) + " ret=" +
				(trimmed == null ? "null" : "record"), mainCols);
		counters("W3.update");

		nameKeys = nameKeys(names);
		DBRecord created = adapter.updateSettingsRecord(A1, NAME_GAMMA, "", -1);
		writeRow("W3", rowToken, "nonMigrated.updateSettingsRecord(4)", created,
			"a=" + hex(A1) + " n=" + NAME_GAMMA + " k=" +
				hex(created == null ? -1 : created.getKey()) + " ret=" +
				(created == null ? "null" : "record"), mainCols);
		counters("W3.create");
		writeNewNames("W8", nameToken, names, nameKeys, "after=" + NAME_GAMMA);

		// ---- W5: delete by association + name ----
		boolean byName = adapter.removeSettingsRecord(A2, NAME_ALPHA);
		write("W5 " + rowToken + " caller=nonMigrated.removeSettingsRecord(2) a=" + hex(A2) +
			" n=" + NAME_ALPHA + " ret=" + byName);
		counters("W5");

		// ---- W4: delete by row key ----
		boolean byKey = adapter.removeSettingsRecord(beta.getKey());
		write("W4 " + rowToken + " caller=nonMigrated.removeSettingsRecord(1) k=" +
			hex(beta.getKey()) + " ret=" + byKey);
		counters("W4");

		// ---- W6: bulk clear of one association ----
		int keysBefore = adapter.getSettingsKeysForDeletion(A1).length;
		adapter.removeAllSettingsRecords(A1);
		write("W6 " + rowToken + " caller=nonMigrated.removeAllSettingsRecords a=" + hex(A1) +
			" keys=" + keysBefore + " remaining=" + adapter.getSettingsKeys(A1).length);
		counters("W6");

		// ---- W7: range delete through the #0 index ----
		adapter.createSettingsRecord(A3, NAME_ALPHA, "range-a", 1);
		adapter.createSettingsRecord(A4, NAME_BETA, "range-b", 2);
		int rowsBefore = main.getRecordCount();
		adapter.delete(A3, A4, TaskMonitor.DUMMY);
		write("W7 " + rowToken + " caller=nonMigrated.delete(range) lo=" + hex(A3) + " hi=" +
			hex(A4) + " rows=" + rowsBefore + " remaining=" + main.getRecordCount());
		counters("W7");

		// ---- final state: main table, name table (only-add), index sibling ----
		writeTableState("WS", rowToken, "migrated", main);
		writeTableState("WN", nameToken, "migrated", names);
		for (DBRecord record : rows(names)) {
			writeNewNameLine("W8", nameToken, "after=final", record);
		}
		writeIndex("WI", indexToken, main, "final", A1, A2, A3, A4);
		long indexed = 0;
		long indexFnv = FNV_OFFSET;
		RecordIterator it = main.indexIterator(ASSOCIATION_COL, new LongField(Long.MIN_VALUE),
			new LongField(Long.MAX_VALUE), true);
		while (it.hasNext()) {
			DBRecord record = it.next();
			indexFnv = fnvString(indexFnv, "k=" + hex(record.getKey()) + " " +
				rowText(record, main.getSchema().getFieldCount()));
			indexed++;
		}
		write("WI-END " + indexToken + " caller=migrated rows=" + main.getRecordCount() +
			" entries=" + indexed + " delta=" + (main.getRecordCount() - indexed) + " fnv=" +
			hex(indexFnv));
	}

	private void writeRow(String entry, String table, String caller, DBRecord record,
			String prefix, int cols) throws Exception {
		write(entry + " " + table + " caller=" + caller + " " + prefix + " " +
			rowText(record, cols));
	}

	private void writeTableState(String entry, String token, String caller, Table table)
			throws Exception {
		long fnv = FNV_OFFSET;
		long count = 0;
		long first = -1;
		long last = -1;
		int cols = table.getSchema().getFieldCount();
		RecordIterator it = table.iterator();
		while (it.hasNext()) {
			DBRecord record = it.next();
			long key = record.getKey();
			if (first < 0) {
				first = key;
			}
			last = key;
			fnv = fnvString(fnv, "k=" + hex(key) + " " + rowText(record, cols));
			count++;
		}
		write(entry + " " + token + " caller=" + caller + " count=" + count + " first=" +
			hex(first) + " last=" + hex(last) + " fnv=" + hex(fnv));
	}

	private void writeIndex(String entry, String indexToken, Table main, String phase,
			long... associations) throws Exception {
		for (long association : associations) {
			Field[] hits = main.findRecords(new LongField(association), ASSOCIATION_COL);
			List<String> ids = new ArrayList<>();
			for (Field hit : hits) {
				ids.add(keyBinary(hit));
			}
			ids.sort(null);
			write(entry + " " + indexToken + " caller=migrated phase=" + phase + " a=" +
				hex(association) + " n=" + ids.size() + " ids=" +
				hex(fnvString(FNV_OFFSET, String.join(",", ids))));
		}
	}

	/** One line per name row written since the previous snapshot (W8 intern evidence). */
	private void writeNewNames(String entry, String nameToken, Table names, Set<Long> before,
			String phase) throws Exception {
		for (DBRecord record : rows(names)) {
			if (!before.contains(record.getKey())) {
				writeNewNameLine(entry, nameToken, phase, record);
			}
		}
	}

	private void writeNewNameLine(String entry, String nameToken, String phase, DBRecord record)
			throws Exception {
		write(entry + " " + nameToken + " caller=nonMigrated.assignNameIndexValue " + phase +
			" k=" + hex(record.getKey()) + " v=" + record.getString(0) + " " +
			rowText(record, 1));
	}

	private static List<DBRecord> rows(Table table) throws Exception {
		List<DBRecord> list = new ArrayList<>();
		RecordIterator it = table.iterator();
		while (it.hasNext()) {
			list.add(it.next());
		}
		return list;
	}

	private static Set<Long> nameKeys(Table names) throws Exception {
		Set<Long> keys = new LinkedHashSet<>();
		RecordIterator it = names.iterator();
		while (it.hasNext()) {
			keys.add(it.next().getKey());
		}
		return keys;
	}

	private void writeAbsent(String name, String reason) throws Exception {
		String token = name.replace(' ', '_');
		for (String entry : new String[] { "W1", "W2", "W3", "W4", "W5", "W6", "W7", "WS", "WN",
			"WI" }) {
			write(entry + " " + token + " caller=migrated ABSENT reason=" + reason);
		}
	}

	/**
	 * Counter readings go to stdout (runner.log), never into the trace: the trace
	 * body must stay identical whether the switch is off or on, so the counters
	 * cannot be part of it. Reflection keeps one probe source usable against both
	 * the pre-M2 and post-M2 switch class.
	 */
	private static void counters(String op) {
		try {
			Class<?> type = Class.forName("ghidra.program.database.data.SettingsNativeRowSwitch");
			Method method = type.getDeclaredMethod("countersText");
			method.setAccessible(true);
			System.out.println("COUNTERS " + op + " " + method.invoke(null));
		}
		catch (ReflectiveOperationException e) {
			System.out.println("COUNTERS " + op + " unavailable " + e.getClass().getSimpleName());
		}
	}

	/** Canonical row text: key-independent body hash plus column signature. */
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

	private static String property(String name) {
		return Boolean.toString(Boolean.parseBoolean(System.getProperty(name, "false").trim()));
	}

	private static String oneLine(String text) {
		return text == null ? "" : text.replace('\n', ' ').replace('\r', ' ');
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

	private void write(String line) throws Exception {
		out.write(line);
		out.write('\n');
		if (line.startsWith("RESULT") || line.startsWith("TRACE-FNV") || line.startsWith("LEG")) {
			return;
		}
		dataLines++;
		count(line.substring(0, line.indexOf(' ')));
		traceFnv = fnvString(traceFnv, line);
	}

	private void count(String entry) {
		lineCounts.merge(entry, 1, Integer::sum);
	}

	/** Per-entry line counts go to the log only, never into the trace. */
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
