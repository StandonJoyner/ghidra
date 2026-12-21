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
package ghidra.program.database.function;

import java.util.concurrent.atomic.AtomicLong;

/**
 * LS-6 feature switch for the native Function row codec
 * ({@code ghidra.db.nativeFunctionRowCodec.enabled}, default off).
 * <p>
 * This is a classification/evidence gate, not a second path selector (design
 * §3.8, DA219 ruling 5). Which storage serves a row is decided inside
 * {@code db.NativeTableStorage} by the global {@code ghidra.db.nativeTable.*}
 * switches; flipping this switch alone changes no behaviour, and turning it off
 * must reproduce the Java path with unchanged bytes (contract §10.7 rollback
 * clause).
 * <p>
 * <b>LS-6 M2 wires the gate into the two {@code symbolID}-keyed adapters</b>:
 * {@link FunctionAdapterV3} ({@code Function Data}) and
 * {@link ThunkFunctionAdapterV0} ({@code Thunk Functions}) — M2 scope ruling D1
 * of 2026-12-22, chosen because both keep an index sibling
 * ({@code Thunk Functions#0}) and because M1 already measured K1 and the
 * main-table/index row counts on them. The tag adapters
 * ({@code FunctionTagAdapterV0}, {@code FunctionTagMappingAdapterV0}) are
 * deliberately <i>not</i> wired in this milestone (ruling D1), and no schema
 * classifier is added here: {@code forSchema(Schema)} stays a separate unit
 * (ruling D6), so the adapters gate on {@link #isEnabled()} alone.
 * <p>
 * The adapters only count what their own call sites can see. They never select
 * a storage path, and the counters are evidence, never control flow.
 */
final class FunctionNativeRowSwitch {

	static final String ENABLED_PROP = "ghidra.db.nativeFunctionRowCodec.enabled";

	/*
	 * Counter semantics (design §3.4/§3.5; M2 rulings D2/D5, 2026-12-22):
	 *
	 * rowWrites      adapter-issued create/update writes that returned
	 *                successfully. This is NOT the kernel-acceptance counter:
	 *                db.NativeTableStorage exposes no cross-module accessor, and
	 *                M2 does not add one.
	 * rowReads       iterator entry points created by the two wired adapters.
	 *                A successful delete has no counter of its own (the ruling
	 *                fixes the set at six); only its refusal side is counted.
	 * nativeDecodes  those rowReads for which the kernel index stream was
	 *                requested (ghidra.db.nativeL2IndexRow on). Only the thunk
	 *                index read (0x33) can answer that from this module. Rows of
	 *                a full table scan are served, or not, inside
	 *                db.NativeTableStorage, so a full scan counts in rowReads
	 *                only and is never guessed into this bucket.
	 * javaDecodes    the complement of nativeDecodes for that same index read.
	 * writeRefused   row writes whose storage call threw. The exception is
	 *                recorded and rethrown, never swallowed (rollback clause:
	 *                refuse explicitly and account, do not absorb).
	 * deleteRefused  row deletes whose storage call threw, same treatment.
	 *
	 * Deliberately absent: maintenanceWrites and fallbackWarnings. Both are
	 * global quantities of db.NativeIndexFieldIterator; they are read, not
	 * attributed per domain, and are never written here as 0 (DA230 §一.1: the
	 * java leg's fallbackWarnings=0 is a structural vacuous value, not evidence).
	 */
	private static final AtomicLong ROW_WRITES = new AtomicLong();
	private static final AtomicLong ROW_READS = new AtomicLong();
	private static final AtomicLong NATIVE_DECODES = new AtomicLong();
	private static final AtomicLong JAVA_DECODES = new AtomicLong();
	private static final AtomicLong WRITE_REFUSED = new AtomicLong();
	private static final AtomicLong DELETE_REFUSED = new AtomicLong();

	private FunctionNativeRowSwitch() {
	}

	/**
	 * @return true when the native Function row codec is switched on
	 */
	static boolean isEnabled() {
		return Boolean.parseBoolean(System.getProperty(ENABLED_PROP, "false").trim());
	}

	/**
	 * Count one adapter-issued row write that returned successfully.
	 */
	static void recordRowWrite() {
		ROW_WRITES.incrementAndGet();
	}

	/**
	 * Count one iterator entry point created by a wired adapter.
	 */
	static void recordRowRead() {
		ROW_READS.incrementAndGet();
	}

	/**
	 * Count the decode side of an index-backed read and the stream it asked for.
	 * @param nativeIndexStream true when the kernel index stream was requested
	 */
	static void recordIndexDecode(boolean nativeIndexStream) {
		if (nativeIndexStream) {
			NATIVE_DECODES.incrementAndGet();
		}
		else {
			JAVA_DECODES.incrementAndGet();
		}
	}

	/**
	 * Count one row write whose storage call threw; the caller rethrows.
	 */
	static void recordWriteRefused() {
		WRITE_REFUSED.incrementAndGet();
	}

	/**
	 * Count one row delete whose storage call threw; the caller rethrows.
	 */
	static void recordDeleteRefused() {
		DELETE_REFUSED.incrementAndGet();
	}

	static long rowWrites() {
		return ROW_WRITES.get();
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

	static long writeRefused() {
		return WRITE_REFUSED.get();
	}

	static long deleteRefused() {
		return DELETE_REFUSED.get();
	}

	/**
	 * @return the six counters as one deterministic line fragment
	 */
	static String countersText() {
		return "rowWrites=" + rowWrites() + " rowReads=" + rowReads() + " nativeDecodes=" +
			nativeDecodes() + " javaDecodes=" + javaDecodes() + " writeRefused=" + writeRefused() +
			" deleteRefused=" + deleteRefused();
	}
}
