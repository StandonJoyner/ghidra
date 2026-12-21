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
package ghidra.program.database.reloc;

import java.util.concurrent.atomic.AtomicLong;

import db.BinaryField;
import db.ByteField;
import db.Field;
import db.IntField;
import db.LongField;
import db.Schema;
import db.StringField;

/**
 * LS-8 feature switch for the native relocation-cluster row path
 * ({@code ghidra.db.nativeRelocationRowCodec.enabled}, default off).
 * <p>
 * <b>M0 shipped the switch and the schema classifier only.</b> The long-key
 * rows ({@code 0x03}) are served by {@code NativeTableStorage} only when the
 * global {@code ghidra.db.nativeTable.*} switches are on, and the address index
 * ({@code Relocations#0}, {@code 0x33}) is served by
 * {@code NativeIndexFieldIterator} only when
 * {@code ghidra.db.nativeL2IndexRow.enabled} is on. This switch is a
 * classification/evidence gate, not a second path selector (design §3.5
 * option A; DA213 §二.1 ruling A2 gives the same shape for LS-5c).
 * <p>
 * <b>LS-8 M2 wires the gate into {@code RelocationDBAdapterV6} for counting
 * only</b> (design §3.3 items 1-2). While the switch is off
 * {@link #forSchema(Schema)} returns null, no counter moves and no product
 * behaviour changes; while it is on the adapter still uses the same
 * {@code getKey()}/{@code putRecord}/iterator calls as before. The counters
 * below are therefore evidence, never a path selector.
 * <p>
 * Scope reminder (design §3.2): the cluster is one long-key table plus a
 * {@code 0x33} index, so the field-key seam ({@code gn_table_put_fieldkey},
 * {@code FkMode::FixedVar}) is deliberately not used here, and no ABI export is
 * added by this slice.
 */
final class RelocationNativeRowSwitch {

	static final String ENABLED_PROP = "ghidra.db.nativeRelocationRowCodec.enabled";

	/** The relocation-cluster tables this switch can classify (M0: one table). */
	enum Table {
		RELOCATIONS(true);

		private final boolean longKeyRows;

		Table(boolean longKeyRows) {
			this.longKeyRows = longKeyRows;
		}

		/**
		 * True when this table keeps the long-key row shape served by the global
		 * native-table switches; the relocation switch only classifies it and does
		 * not change its storage path.
		 * @return always true for {@code Relocations}
		 */
		boolean usesLongKeyRows() {
			return longKeyRows;
		}
	}

	private RelocationNativeRowSwitch() {
	}

	static boolean isEnabled() {
		return Boolean.parseBoolean(System.getProperty(ENABLED_PROP, "false").trim());
	}

	/**
	 * Classify the relocation table schema.
	 * @param schema table schema
	 * @return the table, or null when the switch is off or the schema is not
	 *         {@code Relocations}
	 */
	static Table forSchema(Schema schema) {
		if (!isEnabled() || schema == null) {
			return null;
		}
		return isRelocations(schema) ? Table.RELOCATIONS : null;
	}

	/*
	 * LS-8 M2 (scope A) counters: only the quantities RelocationDBAdapterV6 can
	 * observe from its own call sites. They are evidence, never a path selector.
	 *
	 * rowWrites        adapter-issued writes that returned successfully. This is
	 *                  NOT the kernel-acceptance counter: db.NativeTableStorage
	 *                  .rowWrites() is package-private and unreachable from this
	 *                  module, and M2 deliberately does not add a db-side
	 *                  accessor for it.
	 * reads            iterator entry points created on the classified table.
	 * nativeDecodes   those reads for which the index stream decoder was
	 *                  requested from the kernel (ghidra.db.nativeL2IndexRow on;
	 *                  Relocations#0 is a 0x33 index, a shape the kernel serves).
	 * javaDecodes     those reads for which the Java B+ tree index stream was
	 *                  requested instead.
	 *
	 * Deliberately absent: maintenanceWrites and fallbackWarnings. Both live in
	 * db.NativeIndexFieldIterator and are only reachable from the db package;
	 * wiring-counts.txt reports them as "deferred to M3", never as 0, and M2 does
	 * not add a cross-module accessor (scope A ruling, 2026-12-21).
	 */
	private static final AtomicLong ROW_WRITES = new AtomicLong();
	private static final AtomicLong READS = new AtomicLong();
	private static final AtomicLong NATIVE_DECODES = new AtomicLong();
	private static final AtomicLong JAVA_DECODES = new AtomicLong();

	/**
	 * Count one adapter-issued write that returned successfully.
	 */
	static void recordRowWrite() {
		ROW_WRITES.incrementAndGet();
	}

	/**
	 * Count one read entry point and the index-stream decoder it asked for.
	 * @param nativeIndexStream true when the kernel index stream was requested
	 */
	static void recordRead(boolean nativeIndexStream) {
		READS.incrementAndGet();
		if (nativeIndexStream) {
			NATIVE_DECODES.incrementAndGet();
		}
		else {
			JAVA_DECODES.incrementAndGet();
		}
	}

	static long rowWrites() {
		return ROW_WRITES.get();
	}

	static long reads() {
		return READS.get();
	}

	static long nativeDecodes() {
		return NATIVE_DECODES.get();
	}

	static long javaDecodes() {
		return JAVA_DECODES.get();
	}

	/**
	 * @return the four counters as one deterministic line fragment
	 */
	static String countersText() {
		return "rowWrites=" + rowWrites() + " reads=" + reads() + " nativeDecodes=" +
			nativeDecodes() + " javaDecodes=" + javaDecodes();
	}

	/**
	 * {@code RelocationDBAdapter.SCHEMA}: key {@code "Index"} ({@link LongField},
	 * schema version 6), 6 columns Address, Status, Type, Values, Bytes,
	 * Symbol Name.
	 */
	private static boolean isRelocations(Schema schema) {
		if (schema.getVersion() != RelocationDBAdapterV6.VERSION ||
			!(schema.getKeyFieldType() instanceof LongField) ||
			!"Index".equals(schema.getKeyName())) {
			return false;
		}
		Field[] fields = schema.getFields();
		String[] names = schema.getFieldNames();
		return fields.length == 6 && fields[0] instanceof LongField &&
			fields[1] instanceof ByteField && fields[2] instanceof IntField &&
			fields[3] instanceof BinaryField && fields[4] instanceof BinaryField &&
			fields[5] instanceof StringField && "Address".equals(names[0]) &&
			"Status".equals(names[1]) && "Type".equals(names[2]) &&
			"Values".equals(names[3]) && "Bytes".equals(names[4]) &&
			"Symbol Name".equals(names[5]);
	}
}
