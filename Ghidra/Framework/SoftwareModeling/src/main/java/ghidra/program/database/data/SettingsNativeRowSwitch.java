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
 * <b>The skeleton ships the switch, the schema classifier and the read-entry
 * counters only</b> (design §6): zero product call sites, no consumer, so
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
 * counted, because {@code M1} is the read-only leg and the design fixed the read
 * entry set at four (R1 {@code Table.findRecords(Field,int)}, R2
 * {@code Table.getRecord(long)}, R3 {@code Table.iterator()}, R4
 * {@code Table.indexIterator(int,Field,Field,boolean)}). R1 and R4 are
 * index-backed, so they additionally land in one of the two decode buckets.
 * Write and delete counters are deliberately absent: the design's write leg
 * ({@code M2}) has not fixed a write-surface list yet, and a counter with no
 * defined surface would only look like evidence.
 * <p>
 * Every counting entry point is inert while the switch is off, so the later
 * wiring keeps the Java path's behaviour and bytes untouched; a counter reading
 * zero because nothing was wired proves nothing (design §4.1 anti-vacuity gate,
 * DA231 §4.4.1).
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
	 * rowReads       read entry points created on the classified tables (R1-R4).
	 *                A full scan (R3) counts here only.
	 * nativeDecodes  those index-backed reads (R1/R4) that asked the kernel for
	 *                the index stream (ghidra.db.nativeL2IndexRow on).
	 * javaDecodes    the complement of nativeDecodes for the same index read.
	 */
	private static final AtomicLong ROW_READS = new AtomicLong();
	private static final AtomicLong NATIVE_DECODES = new AtomicLong();
	private static final AtomicLong JAVA_DECODES = new AtomicLong();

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

	static long rowReads() {
		return ROW_READS.get();
	}

	static long nativeDecodes() {
		return NATIVE_DECODES.get();
	}

	static long javaDecodes() {
		return JAVA_DECODES.get();
	}

	/**
	 * @return the three counters as one deterministic line fragment
	 */
	static String countersText() {
		return "rowReads=" + rowReads() + " nativeDecodes=" + nativeDecodes() + " javaDecodes=" +
			javaDecodes();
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
