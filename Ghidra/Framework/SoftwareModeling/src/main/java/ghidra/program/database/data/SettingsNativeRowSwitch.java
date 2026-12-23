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

import java.util.concurrent.atomic.AtomicLong;

import db.Field;
import db.LongField;
import db.Schema;
import db.ShortField;
import db.StringField;

/**
 * LS-5d feature switch for the native Settings row codec
 * ({@code ghidra.db.nativeSettingsRowCodec.enabled}, default off).
 * <p>
 * <b>{@code M0} shipped the switch, the schema classifier and the read-entry
 * counters; {@code M2} wires the four read entry points at
 * {@link SettingsDBAdapterV1}'s own table call sites for counting only</b>
 * (design §3.6, §4.1 {@code M2}): the adapter still uses the same
 * {@code findRecords}/{@code getRecord}/{@code iterator} calls as before, so
 * flipping this switch alone changes no behaviour and produces the same bytes as
 * the Java path (design §5.4 rollback clause; contract §10.9). Which storage
 * serves a row is still decided inside {@code db.NativeTableStorage} by the
 * global {@code ghidra.db.nativeTable.*} switches, and the {@code #0} index
 * stream by {@code ghidra.db.nativeL2IndexRow}; this class neither reads nor
 * writes those properties, so the C7 defaults stay {@code true}.
 * <p>
 * This is a classification/evidence gate, not a second path selector (design §6,
 * same shape as LS-6 {@code FunctionNativeRowSwitch}, LS-7
 * {@code ReferenceNativeRowSwitch} and LS-8 {@code RelocationNativeRowSwitch}).
 * <p>
 * Counter semantics (design §3.6/§4.2): only the four read entry points are
 * counted, and only for the {@code migrated} caller tag. R1
 * ({@code Table.findRecords(Field,int)}) and R4
 * ({@code Table.indexIterator(int,Field,Field,boolean)}) read through the main
 * table's {@code #0} index sibling, so they additionally land in one of the two
 * decode buckets. R2 ({@code Table.getRecord(long)}) is counted at the row touch
 * itself, never on a {@code SettingsCache} hit above the adapter. R3
 * ({@code Table.iterator()}) counts only the adapter read entry; the
 * {@code addAllValues} full scan has its own {@code fullScans} counter, and the
 * delete paths plus {@code initNameMaps} are tagged {@code nonMigrated.*} and do
 * not move any counter. The two name tables have no production R1/R2/R4 caller
 * (no index, and {@code initNameMaps} is their only iterator), so they are wired
 * as no-ops. Write and delete counters are deliberately absent: this milestone
 * wires the read side only, and a counter with no defined surface would only look
 * like evidence.
 * <p>
 * Every counting entry point is inert while the switch is off, so the wiring
 * keeps the Java path's behaviour and bytes untouched (design §5.4).
 */
final class SettingsNativeRowSwitch {

	static final String ENABLED_PROP = "ghidra.db.nativeSettingsRowCodec.enabled";

	/**
	 * The two schema shapes this switch classifies (design §6). The two main
	 * tables ({@code Default Settings} / {@code Instance Settings}) share one
	 * shape and the two name tables share the other, so the classifier cannot and
	 * must not tell Default from Instance (design §1.1, §6).
	 */
	enum Table {
		/** {@code ver=1}, key {@code SettingsID}, 4 columns. */
		DT_SETTINGS,
		/** {@code ver=1}, key {@code NameIndex}, 1 column. */
		DT_SETTINGS_NAMES
	}

	/*
	 * rowReads       read entry points created on the classified main table (R1-R4,
	 *                migrated caller tag only). A full scan (R3) counts here only.
	 * nativeDecodes  those index-backed reads (R1/R4) that asked the kernel for
	 *                the index stream (ghidra.db.nativeL2IndexRow on).
	 * javaDecodes    the complement of nativeDecodes for the same index read.
	 * fullScans      full-table scans issued by addAllValues
	 *                (nonMigrated.addAllValues). Kept separate from rowReads
	 *                because suggestion-value collection is not an indexed read
	 *                path (design §3.2).
	 */
	private static final AtomicLong ROW_READS = new AtomicLong();
	private static final AtomicLong NATIVE_DECODES = new AtomicLong();
	private static final AtomicLong JAVA_DECODES = new AtomicLong();
	private static final AtomicLong FULL_SCANS = new AtomicLong();

	private SettingsNativeRowSwitch() {
	}

	/**
	 * @return true when the native Settings row codec is switched on
	 */
	static boolean isEnabled() {
		return Boolean.parseBoolean(System.getProperty(ENABLED_PROP, "false").trim());
	}

	/**
	 * Classify a Settings-cluster schema by shape only, never by table name
	 * (design §6).
	 * @param schema table schema
	 * @return the classified shape, or null when the switch is off or the schema
	 *         is neither of the two Settings shapes
	 */
	static Table forSchema(Schema schema) {
		if (!isEnabled() || schema == null) {
			return null;
		}
		if (isSettings(schema)) {
			return Table.DT_SETTINGS;
		}
		if (isSettingsNames(schema)) {
			return Table.DT_SETTINGS_NAMES;
		}
		return null;
	}

	/**
	 * Count one read entry point created on the wired read side.
	 */
	static void recordRowRead() {
		if (!isEnabled()) {
			return;
		}
		ROW_READS.incrementAndGet();
	}

	/**
	 * Count the decode side of an index-backed read and the stream it asked for.
	 * @param nativeIndexStream true when the kernel index stream was requested
	 */
	static void recordIndexDecode(boolean nativeIndexStream) {
		if (!isEnabled()) {
			return;
		}
		if (nativeIndexStream) {
			NATIVE_DECODES.incrementAndGet();
		}
		else {
			JAVA_DECODES.incrementAndGet();
		}
	}

	/**
	 * Count one full-table scan issued by {@code addAllValues}. This is the
	 * {@code nonMigrated.addAllValues} surface and deliberately does not feed
	 * {@link #rowReads()}.
	 */
	static void recordFullScan() {
		if (!isEnabled()) {
			return;
		}
		FULL_SCANS.incrementAndGet();
	}

	static long rowReads() {
		return ROW_READS.get();
	}

	static long nativeDecodes() {
		return NATIVE_DECODES.get();
	}

	static long javaDecodes() {
		return JAVA_DECODES.get();
	}

	static long fullScans() {
		return FULL_SCANS.get();
	}

	/**
	 * @return the four counters as one deterministic line fragment
	 */
	static String countersText() {
		return "rowReads=" + rowReads() + " nativeDecodes=" + nativeDecodes() + " javaDecodes=" +
			javaDecodes() + " fullScans=" + fullScans();
	}

	/**
	 * {@code SettingsDBAdapterV1.V1_SETTINGS_SCHEMA}: key {@code SettingsID}
	 * ({@link LongField}, version 1), 4 columns AssociationID (long), Settings Name
	 * Index (short), Long Value (long), String Value (string).
	 */
	private static boolean isSettings(Schema schema) {
		if (schema.getVersion() != 1 || !(schema.getKeyFieldType() instanceof LongField) ||
			!"SettingsID".equals(schema.getKeyName())) {
			return false;
		}
		Field[] fields = schema.getFields();
		String[] names = schema.getFieldNames();
		return fields.length == 4 && fields[0] instanceof LongField &&
			fields[1] instanceof ShortField && fields[2] instanceof LongField &&
			fields[3] instanceof StringField && "AssociationID".equals(names[0]) &&
			"Settings Name Index".equals(names[1]) && "Long Value".equals(names[2]) &&
			"String Value".equals(names[3]);
	}

	/**
	 * {@code SettingsDBAdapterV1.V1_NAME_TABLE_SCHEMA}: key {@code NameIndex}
	 * ({@link LongField}, version 1), 1 column Settings Name (string).
	 */
	private static boolean isSettingsNames(Schema schema) {
		if (schema.getVersion() != 1 || !(schema.getKeyFieldType() instanceof LongField) ||
			!"NameIndex".equals(schema.getKeyName())) {
			return false;
		}
		Field[] fields = schema.getFields();
		String[] names = schema.getFieldNames();
		return fields.length == 1 && fields[0] instanceof StringField &&
			"Settings Name".equals(names[0]);
	}
}
