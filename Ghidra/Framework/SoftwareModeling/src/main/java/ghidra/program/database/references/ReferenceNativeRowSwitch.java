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
package ghidra.program.database.references;

import java.util.concurrent.atomic.AtomicLong;

/**
 * LS-7 feature switch for the native References row codec
 * ({@code ghidra.db.nativeReferenceRowCodec.enabled}, default off).
 * <p>
 * <b>The M2 skeleton unit shipped the switch, the seven counters and the refusal
 * channel only</b> (design §4.4.9 item 1). The wiring unit (design §4.4.9 item 2)
 * now binds them to the W1–W9 write surfaces and to the {@code #0} index read; it
 * adds call sites only and changes neither this class' interface nor the switch
 * semantics. As with LS-6 {@code M0} ({@code FunctionNativeRowSwitch}, ruling D6),
 * {@code forSchema(Schema)} stays a separate unit, so the wiring gates on
 * {@link #isEnabled()} alone.
 * <p>
 * This is a classification/evidence gate, not a second path selector (design
 * §4.4.2): which storage serves a row is decided inside
 * {@code db.NativeTableStorage} by the global {@code ghidra.db.nativeTable.*}
 * switches, so flipping this switch alone changes no behaviour and turning it off
 * must reproduce the Java path with unchanged bytes (contract §10.8 rollback
 * clause).
 * <p>
 * Every counting entry point is inert while the switch is off, so the wired call
 * sites keep the Java path's behaviour and bytes untouched (design §4.4.2 rollback
 * clause): {@code M1} already showed that a counter reading zero because nothing was
 * wired proves nothing (design §4.4.1 anti-vacuity gate, DA231), so the counters
 * only move while the gate is on.
 */
final class ReferenceNativeRowSwitch {

	static final String ENABLED_PROP = "ghidra.db.nativeReferenceRowCodec.enabled";

	/**
	 * Refusal reason for a storage-layer {@code IOException} on a row write or row
	 * delete (design §4.4.5). The {@code reason} value set is fixed by design §4.4.5;
	 * a new value must be added there first.
	 */
	static final String REFUSE_STORAGE_IO = "storage-io";

	/**
	 * Refusal reason for a {@code Ref Data} row written as NULL while the dynamic
	 * table it must pair with is missing (design §4.4.6).
	 */
	static final String REFUSE_NULL_SENTINEL_NO_DYNTABLE = "null-sentinel-no-dyntable";

	/*
	 * Counter semantics (design §4.4.1/§4.4.2):
	 *
	 * rowWrites      row writes that returned successfully. NOT the kernel-acceptance
	 *                counter: db.NativeTableStorage exposes no cross-module accessor
	 *                and this slice deliberately adds none (§4.4.2, last bullet);
	 *                kernel acceptance is proven by nativeDecodes instead (§4.4.1).
	 * rowDeletes     successful row deletes. A deliberate departure from the LS-6
	 *                six-cell ruling (§4.4.1): the anti-vacuity gate needs a success
	 *                count on the delete side, and only this one cell is broken out.
	 * rowReads       read entry points created on the wired read side. A full scan
	 *                counts here only.
	 * nativeDecodes  those rowReads that asked the kernel for the index stream
	 *                (ghidra.db.nativeL2IndexRow on). A full table scan is never
	 *                guessed into this bucket (§4.4.2).
	 * javaDecodes    the complement of nativeDecodes for the same index read.
	 * writeRefused   row writes whose storage call threw java.io.IOException. The
	 *                caller counts and rethrows, never swallows and never turns it
	 *                into a return value (§4.4.5). Runtime exceptions
	 *                (NullPointerException, IllegalStateException, ...) are never
	 *                counted here.
	 * deleteRefused  row deletes with the same treatment. Single-listed rather than
	 *                folded into writeRefused because this domain has seven
	 *                delete/remove call surfaces (§4.4.5).
	 *
	 * Deliberately absent: maintenanceWrites and fallbackWarnings. Both are global
	 * db quantities, read but never attributed per domain and never written here as
	 * 0 (DA230 §一.1: the java leg's fallbackWarnings=0 is a structural vacuous
	 * value, not evidence).
	 */
	private static final AtomicLong ROW_WRITES = new AtomicLong();
	private static final AtomicLong ROW_DELETES = new AtomicLong();
	private static final AtomicLong ROW_READS = new AtomicLong();
	private static final AtomicLong NATIVE_DECODES = new AtomicLong();
	private static final AtomicLong JAVA_DECODES = new AtomicLong();
	private static final AtomicLong WRITE_REFUSED = new AtomicLong();
	private static final AtomicLong DELETE_REFUSED = new AtomicLong();

	private ReferenceNativeRowSwitch() {
	}

	/**
	 * @return true when the native References row codec is switched on
	 */
	static boolean isEnabled() {
		return Boolean.parseBoolean(System.getProperty(ENABLED_PROP, "false").trim());
	}

	/**
	 * Count one row write that returned successfully.
	 */
	static void recordRowWrite() {
		if (!isEnabled()) {
			return;
		}
		ROW_WRITES.incrementAndGet();
	}

	/**
	 * Count one row delete that returned successfully.
	 */
	static void recordRowDelete() {
		if (!isEnabled()) {
			return;
		}
		ROW_DELETES.incrementAndGet();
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
	 * Count one row write whose storage call threw {@code IOException} and print its
	 * refusal line. The caller rethrows the same exception (design §4.4.5).
	 * <p>
	 * The two write-refusal causes (storage refusal and the NULL-sentinel pairing
	 * failure of §4.4.6) share this one counter and are told apart by
	 * {@code reason} ({@link #REFUSE_STORAGE_IO} /
	 * {@link #REFUSE_NULL_SENTINEL_NO_DYNTABLE}); the line is printed once and the
	 * headless harness writes it to both {@code invariants.txt} and the stage log
	 * (owner ruling 2026-12-22).
	 * @param reason refusal reason token, one of the design §4.4.5 values
	 */
	static void recordWriteRefused(String reason) {
		if (!isEnabled()) {
			return;
		}
		WRITE_REFUSED.incrementAndGet();
		printRefusal(reason);
	}

	/**
	 * Count one row delete whose storage call threw {@code IOException} and print its
	 * refusal line. The caller rethrows the same exception (design §4.4.5).
	 * @param reason refusal reason token
	 */
	static void recordDeleteRefused(String reason) {
		if (!isEnabled()) {
			return;
		}
		DELETE_REFUSED.incrementAndGet();
		printRefusal(reason);
	}

	private static void printRefusal(String reason) {
		System.out.println("REFUSE reason=" + reason);
	}

	static long rowWrites() {
		return ROW_WRITES.get();
	}

	static long rowDeletes() {
		return ROW_DELETES.get();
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
	 * @return the seven counters as one deterministic line fragment
	 */
	static String countersText() {
		return "rowWrites=" + rowWrites() + " rowDeletes=" + rowDeletes() + " rowReads=" +
			rowReads() + " nativeDecodes=" + nativeDecodes() + " javaDecodes=" + javaDecodes() +
			" writeRefused=" + writeRefused() + " deleteRefused=" + deleteRefused();
	}
}
