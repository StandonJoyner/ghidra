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
// LS-5d M2c: constructed Settings payload, digest and cross-engine read probe.
//
// Implements the payload shapes of the slice design §4.3 ①–⑧ on a freshly
// constructed database with the four Settings tables (design §4.2.2 D1), then
// writes the requested leg's `.gbf`:
//
//   baseline  write payload -> saveAs <out>/payload-baseline.gbf
//   undoredo  write payload -> saveAs <out>/payload-baseline.gbf
//             -> undo (intermediate state never read) -> redo
//             -> saveAs <out>/payload-final.gbf
//   read      open a stored `.gbf` read-only and emit Java digests / row dumps
//
// The payload database is constructed, not the corpus: D3 requires the first
// name index to be 1 (K2), which only holds when the name table starts empty;
// the corpus name tables already hold one row. The manifest records
// constructed=true, the leg, the corpus tag and the database sha256.
//
// Digest shapes are the committed oracle shapes:
//   main tables  TableDigest.java: keyfnv over 8-byte big-endian keys, bodyfnv
//                over per-column (-1 | length + value) in schema order
//   `#0` sibling TableRawDigest.java: keyfnv over indexedValue bytes followed by
//                primary-key bytes, bodyfnv = FNV offset basis
//
// Args:
//   write <leg> <corpus> <out-dir> <baseline|undoredo>
//   read  <db-file> <out-prefix>
//
// The leg is recorded only; the switch values come from the JVM properties the
// runner sets (design §4.2.2 three legs).

package ghidra.program.database.data;

import java.io.*;
import java.nio.charset.StandardCharsets;
import java.util.*;

import db.*;
import db.buffers.LocalBufferFile;
import ghidra.util.task.TaskMonitor;

public class SettingsM2cPayload {

	private static final String DEFAULT_SETTINGS = "Default Settings";
	private static final String INSTANCE_SETTINGS = "Instance Settings";

	private static final String[] MAIN_TABLES = { DEFAULT_SETTINGS, INSTANCE_SETTINGS };
	private static final String[] ALL_TABLES = { DEFAULT_SETTINGS, DEFAULT_SETTINGS + " Names",
		INSTANCE_SETTINGS, INSTANCE_SETTINGS + " Names" };

	private static final int ASSOCIATION_COL = 0;
	private static final int NAME_INDEX_COL = 1;
	private static final int LONG_VALUE_COL = 2;
	private static final int STRING_VALUE_COL = 3;

	/** Synthetic keys in the M2b range; no corpus address or datatype id collides. */
	private static final long A1 = 0x4c5335444d320001L;
	private static final long A2 = 0x4c5335444d320002L;
	private static final long A3 = 0x4c5335444d320003L;
	private static final long A4 = 0x4c5335444d320004L;
	private static final long A6 = 0x4c5335444d320006L;

	private static final String N1 = "LS5D-M2C-ALPHA";
	private static final String N2 = "LS5D-M2C-BETA";
	private static final String N3 = "LS5D-M2C-GAMMA";
	private static final String N4 = "LS5D-M2C-DELTA";

	private static final long FNV_OFFSET = 0xcbf29ce484222325L;
	private static final long FNV_PRIME = 0x100000001b3L;

	private final PrintWriter log;
	private int step = 0;

	private SettingsM2cPayload(PrintWriter log) {
		this.log = log;
	}

	public static void main(String[] args) throws Exception {
		if (args.length < 1) {
			throw new IllegalArgumentException("usage: SettingsM2cPayload write|read ...");
		}
		switch (args[0]) {
			case "write" -> write(args);
			case "read" -> read(args);
			default -> throw new IllegalArgumentException("unknown mode: " + args[0]);
		}
	}

	/* ==================== write ==================== */

	private static void write(String[] args) throws Exception {
		if (args.length != 5) {
			throw new IllegalArgumentException(
				"usage: write <leg> <corpus> <out-dir> <baseline|undoredo>");
		}
		String leg = args[1];
		String corpus = args[2];
		PathHolder out = new PathHolder(new File(args[3]));
		String mode = args[4];
		out.mkdirs();
		try (PrintWriter log = new PrintWriter(new OutputStreamWriter(
			new FileOutputStream(new File(out.dir, "payload.log")), StandardCharsets.UTF_8))) {
			new SettingsM2cPayload(log).runWrite(leg, corpus, out, mode);
		}
	}

	private void runWrite(String leg, String corpus, PathHolder out, String mode) throws Exception {
		log.println("LEG requested leg=" + leg + " corpus=" + corpus + " mode=" + mode +
			" nativeBufferMgr=" + prop("ghidra.db.nativeBufferMgr.enabled") + " nativeManaged=" +
			prop("ghidra.db.nativeManaged.enabled") + " nativeTable=" +
			prop("ghidra.db.nativeTable.enabled") + " nativeL2IndexRow=" +
			prop("ghidra.db.nativeL2IndexRow.enabled") + " nativeSettingsRowCodec=" +
			prop("ghidra.db.nativeSettingsRowCodec.enabled"));

		DBHandle db = new DBHandle(256, 4 * 1024 * 1024);
		try {
			long tx = db.startTransaction();
			for (String name : MAIN_TABLES) {
				new SettingsDBAdapterV1(name, db, true);
			}
			db.endTransaction(tx, true);
			log.println("TABLES created=" + db.getTableCount() + " empty=" + rowsTxt(db));

			tx = db.startTransaction();
			for (String name : MAIN_TABLES) {
				SettingsDBAdapterV1 adapter = new SettingsDBAdapterV1(name, db, false);
				Table main = db.getTable(name);
				Table names = db.getTable(name + " Names");
				writePayload(adapter, main, names);
			}
			db.endTransaction(tx, true);

			log.println("COUNTERS " + SettingsNativeRowSwitch.countersText());
			log.println("NAME-FIRST " + nameFirst(db));

			// In-JVM state (Java oracle) before any save.
			for (String name : ALL_TABLES) {
				log.println(digestLine(db.getTable(name)));
			}
			for (String name : MAIN_TABLES) {
				log.println(indexDigestLine(db.getTable(name), ASSOCIATION_COL));
			}
			for (String name : ALL_TABLES) {
				dumpRows(db.getTable(name), new File(out.dir, "rows-" + token(name) + ".txt"));
			}
			for (String name : MAIN_TABLES) {
				dumpIndexRows(db.getTable(name), ASSOCIATION_COL,
					new File(out.dir, "rows-" + token(name) + "-idx0.txt"));
			}

			File baseline = new File(out.dir,
				mode.equals("baseline") ? "payload.gbf" : "payload-baseline.gbf");
			baseline.delete();
			db.saveAs(baseline, false, TaskMonitor.DUMMY);
			log.println("SAVE baseline=" + baseline.getName() + " rows=" + rowsTxt(db));

			if (mode.equals("undoredo")) {
				boolean undone = db.undo();
				// Strict: the undone state is never read or digested.
				boolean redone = db.redo();
				log.println("UNDO " + undone + " REDO " + redone);
				if (!undone || !redone) {
					throw new IOException("undo/redo not available: undo=" + undone +
						" redo=" + redone);
				}
				File fin = new File(out.dir, "payload-final.gbf");
				fin.delete();
				db.saveAs(fin, false, TaskMonitor.DUMMY);
				log.println("SAVE final=" + fin.getName() + " rows=" + rowsTxt(db));
			}
			log.println("RESULT: PASS leg=" + leg + " corpus=" + corpus + " mode=" + mode);
		}
		finally {
			db.close();
		}
	}

	private void writePayload(SettingsDBAdapterV1 adapter, Table main, Table names)
			throws Exception {
		// ① two new names (index 1, 2) covering intern miss; ② same association,
		// two names; ⑤ string null / whitespace / empty; ④ long 0/-1/Long.MIN.
		create(adapter, main, names, A1, N1, "  padded value  ", 0, "1-new-name");
		create(adapter, main, names, A1, N2, null, -1, "2-null-string");
		// ③ the same name across two associations reuses one index (intern hit).
		create(adapter, main, names, A2, N1, "", Long.MIN_VALUE, "3-cross-association");
		// W3 value update: the shell trims the string before it reaches the row.
		DBRecord upd = adapter.updateSettingsRecord(A1, N2, "  trimmed  ", 7);
		line("W3", main, "a=" + hex(A1) + " n=" + N2 + " k=" +
			(upd == null ? "null" : hex(upd.getKey())) + " trimmed=" +
			(upd == null ? "null" : upd.getString(STRING_VALUE_COL)));
		// W3 create-on-miss: a third name (index 3), blank normalised to null.
		DBRecord created = adapter.updateSettingsRecord(A1, N3, "", -1);
		line("W3c", main, "a=" + hex(A1) + " n=" + N3 + " k=" +
			(created == null ? "null" : hex(created.getKey())) + " str=" +
			(created == null ? "null" : created.getString(STRING_VALUE_COL)));
		// ⑦ range delete: two rows in [A3,A4], delete(min,max), names must not shrink.
		create(adapter, main, names, A3, N1, "range-a", 1, "4-range-lo");
		create(adapter, main, names, A3, N2, "range-b", 2, "5-range-lo-2");
		create(adapter, main, names, A4, N4, "range-c", 3, "6-range-hi");
		String namesBeforeDelete = digestLine(names);
		int rowsBeforeDelete = main.getRecordCount();
		adapter.delete(A3, A4, TaskMonitor.DUMMY);
		int rowsAfterDelete = main.getRecordCount();
		log.println("RANGE main=" + token(main.getName()) + " rows=" + rowsBeforeDelete + "->" +
			rowsAfterDelete + " names=" + names.getRecordCount());
		// ⑧ bulk clear: two rows under A6, then removeAllSettingsRecords(A6).
		create(adapter, main, names, A6, N1, "bulk-a", 4, "7-bulk-a");
		create(adapter, main, names, A6, N2, "bulk-b", 5, "8-bulk-b");
		int a6Before = adapter.getSettingsKeys(A6).length;
		adapter.removeAllSettingsRecords(A6);
		int a6After = adapter.getSettingsKeys(A6).length;
		log.println("BULK main=" + token(main.getName()) + " a=" + hex(A6) + " rows=" + a6Before +
			"->" + a6After);
		String namesAfterDelete = digestLine(names);
		log.println("NAMES-STABLE main=" + token(main.getName()) + " before=[" +
			namesBeforeDelete + "] after=[" + namesAfterDelete + "] equal=" +
			namesBeforeDelete.equals(namesAfterDelete));
		log.println("NAMES-ONLY-ADD main=" + token(main.getName()) + " rows=" + names.getRecordCount());
		checkAssociations(adapter, main, A1, A2);
	}

	private void checkAssociations(SettingsDBAdapterV1 adapter, Table main, long... assoc)
			throws IOException {
		for (long a : assoc) {
			log.println("ASSOC main=" + token(main.getName()) + " a=" + hex(a) + " rows=" +
				adapter.getSettingsKeys(a).length);
		}
	}

	private void create(SettingsDBAdapterV1 adapter, Table main, Table names, long assoc,
			String name, String str, long lng, String label) throws IOException {
		DBRecord rec = adapter.createSettingsRecord(assoc, name, str, lng);
		line("W1", main, "label=" + label + " a=" + hex(assoc) + " n=" + name + " k=" +
			hex(rec.getKey()) + " long=" + lng + " str=" + (str == null ? "<null>" : "[" + str + "]")
			+ " nameIndex=" + rec.getShortValue(NAME_INDEX_COL));
	}

	private void line(String entry, Table main, String detail) {
		log.println(entry + " " + token(main.getName()) + " step=" + (++step) + " " + detail);
	}

	/* ==================== read ==================== */

	private static void read(String[] args) throws Exception {
		if (args.length != 3) {
			throw new IllegalArgumentException("usage: read <db-file> <out-prefix>");
		}
		File dbFile = new File(args[1]);
		String prefix = args[2];
		LocalBufferFile bf = new LocalBufferFile(dbFile, true);
		DBHandle db = new DBHandle(bf);
		try (PrintWriter log = new PrintWriter(new OutputStreamWriter(
			new FileOutputStream(prefix + "-digest.txt"), StandardCharsets.UTF_8))) {
			log.println("LEG read file=" + dbFile.getName() + " switches=" +
				prop("ghidra.db.nativeBufferMgr.enabled") + "," +
				prop("ghidra.db.nativeManaged.enabled") + "," +
				prop("ghidra.db.nativeTable.enabled") + "," +
				prop("ghidra.db.nativeL2IndexRow.enabled") + "," +
				prop("ghidra.db.nativeSettingsRowCodec.enabled"));
			for (String name : ALL_TABLES) {
				Table t = db.getTable(name);
				if (t == null) {
					log.println("DIGEST " + name + " missing=1");
					continue;
				}
				log.println(digestLine(t));
			}
			for (String name : MAIN_TABLES) {
				Table t = db.getTable(name);
				if (t == null) {
					log.println("DIGEST " + name + "#" + ASSOCIATION_COL + " missing=1");
					continue;
				}
				log.println(indexDigestLine(t, ASSOCIATION_COL));
				log.println(multisetLine(t, ASSOCIATION_COL, name));
			}
			for (String name : ALL_TABLES) {
				Table t = db.getTable(name);
				if (t != null) {
					dumpRows(t, new File(prefix + "-rows-" + token(name) + ".txt"));
				}
			}
			for (String name : MAIN_TABLES) {
				Table t = db.getTable(name);
				if (t != null) {
					dumpIndexRows(t, ASSOCIATION_COL,
						new File(prefix + "-rows-" + token(name) + "-idx0.txt"));
				}
			}
			log.println("RESULT: PASS read file=" + dbFile.getName());
		}
		finally {
			db.close();
		}
	}

	/* ==================== digests ==================== */

	private static String digestLine(Table table) throws IOException {
		long keyFnv = FNV_OFFSET;
		long bodyFnv = FNV_OFFSET;
		int columns = table.getSchema().getFieldCount();
		int count = 0;
		RecordIterator it = table.iterator();
		while (it.hasNext()) {
			DBRecord rec = it.next();
			keyFnv = fnvLong(keyFnv, rec.getKey());
			for (int i = 0; i < columns; i++) {
				byte[] value = rec.getBinaryData(i);
				if (value == null) {
					bodyFnv = fnvInt(bodyFnv, -1);
				}
				else {
					bodyFnv = fnvInt(bodyFnv, value.length);
					bodyFnv = fnv(bodyFnv, value, value.length);
				}
			}
			count++;
		}
		return "DIGEST " + table.getName() + " count=" + count + " keyfnv=" +
			Long.toHexString(keyFnv) + " bodyfnv=" + Long.toHexString(bodyFnv);
	}

	private static String indexDigestLine(Table table, int column) throws IOException {
		long keyFnv = FNV_OFFSET;
		int count = 0;
		RecordIterator it = table.indexIterator(column);
		while (it.hasNext()) {
			DBRecord rec = it.next();
			byte[] bytes = indexKey(rec, column);
			keyFnv = fnv(keyFnv, bytes, bytes.length);
			count++;
		}
		return "DIGEST " + table.getName() + "#" + column + " count=" + count +
			" keyfnv=" + Long.toHexString(keyFnv) + " bodyfnv=" + Long.toHexString(FNV_OFFSET);
	}

	private static String multisetLine(Table table, int column, String label) throws IOException {
		long[] a = collectAssociations(table, false);
		long[] b = collectAssociations(table, true);
		Arrays.sort(a);
		Arrays.sort(b);
		boolean equal = Arrays.equals(a, b);
		return "MULTISET " + label + " a_count=" + a.length + " b_count=" + b.length +
			" a_fnv=" + Long.toHexString(fnvLongs(a)) + " b_fnv=" + Long.toHexString(fnvLongs(b)) +
			" equal=" + (equal ? 1 : 0);
	}

	private static long[] collectAssociations(Table table, boolean index) throws IOException {
		List<Long> values = new ArrayList<>();
		if (index) {
			RecordIterator it = table.indexIterator(ASSOCIATION_COL, new LongField(Long.MIN_VALUE),
				new LongField(Long.MAX_VALUE), true);
			while (it.hasNext()) {
				values.add(it.next().getLongValue(ASSOCIATION_COL));
			}
		}
		else {
			RecordIterator it = table.iterator();
			while (it.hasNext()) {
				values.add(it.next().getLongValue(ASSOCIATION_COL));
			}
		}
		long[] out = new long[values.size()];
		for (int i = 0; i < out.length; i++) {
			out[i] = values.get(i);
		}
		return out;
	}

	private static long fnvLongs(long[] sorted) {
		long state = FNV_OFFSET;
		for (long v : sorted) {
			state = fnvLong(state, v);
		}
		return state;
	}

	/* ==================== dumps ==================== */

	private static void dumpRows(Table table, File file) throws IOException {
		try (PrintWriter out = new PrintWriter(new OutputStreamWriter(
			new FileOutputStream(file), StandardCharsets.UTF_8))) {
			int cols = table.getSchema().getFieldCount();
			RecordIterator it = table.iterator();
			while (it.hasNext()) {
				DBRecord rec = it.next();
				StringBuilder sb = new StringBuilder();
				sb.append(table.getName()).append('|').append(hex(rec.getKey()));
				for (int i = 0; i < cols; i++) {
					byte[] value = rec.getBinaryData(i);
					sb.append('|').append(i).append('=').append(value == null ? "<null>" : hex(value));
				}
				out.println(sb);
			}
		}
	}

	private static void dumpIndexRows(Table table, int column, File file) throws IOException {
		try (PrintWriter out = new PrintWriter(new OutputStreamWriter(
			new FileOutputStream(file), StandardCharsets.UTF_8))) {
			RecordIterator it = table.indexIterator(column);
			while (it.hasNext()) {
				DBRecord rec = it.next();
				out.println(table.getName() + "#" + column + "|" +
					hex(rec.getFieldValue(column).getBinaryData()) + "|" +
					hex(rec.getKeyField().getBinaryData()));
			}
		}
	}

	private static String nameFirst(DBHandle db) throws IOException {
		StringBuilder sb = new StringBuilder();
		for (String name : MAIN_TABLES) {
			Table names = db.getTable(name + " Names");
			RecordIterator it = names.iterator();
			if (it.hasNext()) {
				DBRecord rec = it.next();
				sb.append(token(name)).append(":index=").append(rec.getKey()).append(":name=")
						.append(rec.getString(0)).append(' ');
			}
		}
		return sb.toString().trim();
	}

	private static String rowsTxt(DBHandle db) throws IOException {
		StringBuilder sb = new StringBuilder();
		for (String name : ALL_TABLES) {
			Table t = db.getTable(name);
			if (t != null) {
				sb.append(token(name)).append('=').append(t.getRecordCount()).append(' ');
			}
		}
		return sb.toString().trim();
	}

	/* ==================== helpers ==================== */

	private static byte[] indexKey(DBRecord rec, int column) {
		byte[] indexed = rec.getFieldValue(column).getBinaryData();
		byte[] primaryKey = rec.getKeyField().getBinaryData();
		byte[] bytes = new byte[indexed.length + primaryKey.length];
		System.arraycopy(indexed, 0, bytes, 0, indexed.length);
		System.arraycopy(primaryKey, 0, bytes, indexed.length, primaryKey.length);
		return bytes;
	}

	private static long fnv(long state, byte[] bytes, int length) {
		for (int i = 0; i < length; i++) {
			state ^= bytes[i] & 0xffL;
			state *= FNV_PRIME;
		}
		return state;
	}

	private static long fnvInt(long state, int value) {
		return fnv(state, new byte[] { (byte) (value >>> 24), (byte) (value >>> 16),
			(byte) (value >>> 8), (byte) value }, 4);
	}

	private static long fnvLong(long state, long value) {
		return fnv(state, new byte[] { (byte) (value >>> 56), (byte) (value >>> 48),
			(byte) (value >>> 40), (byte) (value >>> 32), (byte) (value >>> 24),
			(byte) (value >>> 16), (byte) (value >>> 8), (byte) value }, 8);
	}

	private static String hex(long value) {
		return String.format("%016x", value);
	}

	private static String hex(byte[] bytes) {
		StringBuilder text = new StringBuilder(bytes.length * 2);
		for (byte b : bytes) {
			text.append(Character.forDigit((b >> 4) & 0xf, 16));
			text.append(Character.forDigit(b & 0xf, 16));
		}
		return text.toString();
	}

	private static String token(String name) {
		return name.replace(' ', '_');
	}

	private static String prop(String name) {
		return System.getProperty(name, "<unset>");
	}

	private static final class PathHolder {
		private final File dir;

		PathHolder(File dir) {
			this.dir = dir;
		}

		void mkdirs() throws IOException {
			if (!dir.isDirectory() && !dir.mkdirs()) {
				throw new IOException("cannot create " + dir);
			}
		}
	}
}
