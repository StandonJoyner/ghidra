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
package db;

import java.io.File;
import java.lang.foreign.Arena;
import java.lang.foreign.FunctionDescriptor;
import java.lang.foreign.MemorySegment;
import java.lang.foreign.SymbolLookup;
import java.lang.foreign.ValueLayout;
import java.lang.invoke.MethodHandle;
import java.nio.charset.StandardCharsets;

import ghidra.util.Msg;

/**
 * FFM client for the LS-4 A13 row-write exports (DA179 W1):
 * {@code gn_addr_map_put_entries} and {@code gn_addr_map_append_entry}.
 * <p>
 * This class owns no address-map semantics. It forwards already-computed
 * {@code Space Name} / {@code Segment} / {@code Deleted} values to the kernel,
 * which owns the row body codec, the dense {@code 0..count-1} key rule of
 * {@code setEntries}, the explicit-key append rule of {@code addBaseAddress} and
 * the batch rollback. The Java adapter keeps the naming rule, the
 * {@code Address} construction and the base-address array bookkeeping.
 * <p>
 * The feature is gated by {@code ghidra.db.nativeA13Write.enabled} (default
 * false). When the switch is off {@link #get()} returns {@code null} and the
 * caller keeps the Java row writer. When the switch is on but the DLL,
 * build-id, ABI or a symbol is unavailable, {@link #get()} throws
 * {@link UnsupportedOperationException}: an enabled write path must not fall
 * back silently.
 */
public final class NativeA13Write {

	private static final String DLL_NAME = "ghidra_native.dll";
	private static final String ENABLED_PROP = "ghidra.db.nativeA13Write.enabled";
	private static final String BUILD_ID_RESOURCE = "/ghidra_native_build.properties";
	private static final int EXPECTED_MAJOR = 1;

	private static final int GN_OK = 0;
	private static final int GN_E_ILLEGAL_ARG = -4;
	private static final int GN_E_ILLEGAL_STATE = -7;

	/** `StringField` encodes a signed big-endian length; the kernel caps at 16 bits. */
	private static final int MAX_SPACE_NAME_LEN = 65535;

	/**
	 * C layout of {@code gn_addr_map_row_v1}: `const char *` at 0, `int32_t` at
	 * `ptrSize`, `int32_t` at `ptrSize + 4`, `uint8_t` at `ptrSize + 8`, padded to
	 * the pointer alignment. Computed explicitly so the binding does not depend on
	 * a platform struct layout.
	 */
	private static final long POINTER_SIZE = ValueLayout.ADDRESS.byteSize();
	private static final long ROW_STRIDE = align(POINTER_SIZE + 4 + 4 + 1, POINTER_SIZE);
	private static final long NAME_OFFSET = 0;
	private static final long NAME_LEN_OFFSET = POINTER_SIZE;
	private static final long SEGMENT_OFFSET = POINTER_SIZE + 4;
	private static final long DELETED_OFFSET = POINTER_SIZE + 8;

	private static volatile Loader loader;
	private static volatile boolean loadAttempted;
	private static volatile String loadFailure;

	private final MethodHandle putEntriesH;
	private final MethodHandle appendEntryH;
	private final MethodHandle lastErrorH;

	private NativeA13Write(Loader loader) {
		this.putEntriesH = loader.putEntriesH;
		this.appendEntryH = loader.appendEntryH;
		this.lastErrorH = loader.lastErrorH;
	}

	/** @return true when the write switch is on (the DLL may still be absent) */
	public static boolean isRequested() {
		return Boolean.getBoolean(ENABLED_PROP);
	}

	/**
	 * @return the loaded client when the switch is on
	 * @throws UnsupportedOperationException when the switch is on but the kernel
	 *         (DLL, build-id, ABI or symbols) is unavailable - never a silent
	 *         fallback to the Java row writer
	 */
	public static NativeA13Write get() {
		if (!isRequested()) {
			return null;
		}
		Loader current = loader;
		if (current != null) {
			return current.client;
		}
		synchronized (NativeA13Write.class) {
			if (loader == null && !loadAttempted) {
				loadAttempted = true;
				loader = load();
			}
		}
		if (loader == null) {
			throw new UnsupportedOperationException(
				"ghidra.db.nativeA13Write.enabled is set but the native write kernel is " +
					"unavailable" + (loadFailure == null ? "" : ": " + loadFailure));
		}
		return loader.client;
	}

	private static Loader load() {
		Arena arena = null;
		try {
			File dll = NativeDll.locate(DLL_NAME);
			if (dll == null) {
				loadFailure = "DLL not found";
				return null;
			}
			if (!NativeDll.verifyBuildId(dll, BUILD_ID_RESOURCE)) {
				loadFailure = "build-id mismatch for " + dll;
				return null;
			}
			arena = Arena.ofShared();
			SymbolLookup symbols = SymbolLookup.libraryLookup(dll.toPath(), arena);
			MethodHandle abiH = NativeDll.bind(symbols, "gn_abi_version",
				FunctionDescriptor.of(ValueLayout.JAVA_INT));
			int abi = (int) abiH.invokeExact();
			if ((abi >>> 16) != EXPECTED_MAJOR) {
				loadFailure = "wrong ABI 0x" + Integer.toHexString(abi) + " in " + dll;
				arena.close();
				return null;
			}
			Loader loaded = new Loader(arena,
				NativeDll.bind(symbols, "gn_addr_map_put_entries",
					FunctionDescriptor.of(ValueLayout.JAVA_INT, ValueLayout.JAVA_LONG,
						ValueLayout.ADDRESS, ValueLayout.JAVA_INT, ValueLayout.ADDRESS)),
				NativeDll.bind(symbols, "gn_addr_map_append_entry",
					FunctionDescriptor.of(ValueLayout.JAVA_INT, ValueLayout.JAVA_LONG,
						ValueLayout.ADDRESS, ValueLayout.JAVA_LONG, ValueLayout.ADDRESS,
						ValueLayout.ADDRESS)),
				NativeDll.bind(symbols, "gn_last_error",
					FunctionDescriptor.of(ValueLayout.ADDRESS)));
			Msg.info(NativeA13Write.class, "native A13 write ACTIVE dll=" +
				dll.getAbsolutePath() + " abi=0x" + Integer.toHexString(abi));
			return loaded;
		}
		catch (Throwable t) {
			loadFailure = String.valueOf(t);
			Msg.debug(NativeA13Write.class, "native A13 write load failed: " + t);
			if (arena != null) {
				try {
					arena.close();
				}
				catch (Throwable ignored) {
					// already failing
				}
			}
			return null;
		}
	}

	/**
	 * Write one dense {@code 0..count-1} batch into an empty {@code ADDRESS MAP}
	 * table ({@code AddressMapDBAdapterV1.setEntries}).
	 * @param table the address-map table
	 * @param names {@code Space Name} values, one per row
	 * @param segments {@code Segment} values, one per row
	 * @param deleted {@code Deleted} values, one per row
	 * @throws IllegalArgumentException a null or over-long name, or a kernel -4
	 * @throws IllegalStateException the table is not empty, or a key exists (-7)
	 * @throws java.io.IOException a bad handle, a low-level write failure or a
	 *         failed rollback
	 */
	public void putEntries(Table table, String[] names, int[] segments, boolean[] deleted)
			throws java.io.IOException {
		if (names.length != segments.length || names.length != deleted.length) {
			throw new IllegalArgumentException("address map row arrays differ in length");
		}
		long tableHandle = tableHandle(table);
		try (Arena arena = Arena.ofConfined()) {
			MemorySegment rows = names.length == 0 ? MemorySegment.NULL
					: arena.allocate(ROW_STRIDE * names.length, 8);
			for (int i = 0; i < names.length; i++) {
				writeRow(arena, rows, i * ROW_STRIDE, names[i], segments[i], deleted[i]);
			}
			MemorySegment outWritten = arena.allocate(ValueLayout.JAVA_INT);
			int rc = (int) putEntriesH.invokeExact(tableHandle, rows, names.length, outWritten);
			check(rc, "gn_addr_map_put_entries");
		}
		catch (java.io.IOException | RuntimeException e) {
			throw e;
		}
		catch (Throwable t) {
			throw new IllegalStateException("gn_addr_map_put_entries: " + t, t);
		}
	}

	/**
	 * Append one row under the caller's key
	 * ({@code AddressMapDBAdapterV1.addBaseAddress}).
	 * @param table the address-map table
	 * @param key the key the caller computed ({@code addresses.length})
	 * @param name {@code Space Name}
	 * @param segment {@code Segment}
	 * @param deleted {@code Deleted}
	 * @return the stored key
	 * @throws IllegalArgumentException a negative key, a null or over-long name
	 * @throws IllegalStateException the key already exists (-7)
	 * @throws java.io.IOException a bad handle or a low-level write failure
	 */
	public long appendEntry(Table table, long key, String name, int segment, boolean deleted)
			throws java.io.IOException {
		long tableHandle = tableHandle(table);
		try (Arena arena = Arena.ofConfined()) {
			MemorySegment row = arena.allocate(ROW_STRIDE, 8);
			writeRow(arena, row, 0, name, segment, deleted);
			MemorySegment outKey = arena.allocate(ValueLayout.JAVA_LONG);
			MemorySegment outInserted = arena.allocate(ValueLayout.JAVA_BYTE);
			int rc = (int) appendEntryH.invokeExact(tableHandle, row, key, outKey, outInserted);
			check(rc, "gn_addr_map_append_entry");
			return outKey.get(ValueLayout.JAVA_LONG, 0);
		}
		catch (java.io.IOException | RuntimeException e) {
			throw e;
		}
		catch (Throwable t) {
			throw new IllegalStateException("gn_addr_map_append_entry: " + t, t);
		}
	}

	private static long tableHandle(Table table) throws java.io.IOException {
		if (table == null) {
			throw new IllegalArgumentException("null address map table");
		}
		long handle = table.nativeProjectionHandle();
		if (handle == 0) {
			throw new UnsupportedOperationException(
				"the Address Map table has no native projection handle; the native write " +
					"path needs the native table backend");
		}
		return handle;
	}

	private static void writeRow(Arena arena, MemorySegment rows, long offset, String name,
			int segment, boolean deleted) {
		if (name == null) {
			throw new IllegalArgumentException("null Space Name");
		}
		byte[] bytes = name.getBytes(StandardCharsets.UTF_8);
		if (bytes.length > MAX_SPACE_NAME_LEN) {
			throw new IllegalArgumentException("Space Name exceeds " + MAX_SPACE_NAME_LEN +
				" UTF-8 bytes");
		}
		MemorySegment nameSegment = arena.allocate(Math.max(1, bytes.length), 1);
		if (bytes.length > 0) {
			MemorySegment.copy(bytes, 0, nameSegment, ValueLayout.JAVA_BYTE, 0, bytes.length);
		}
		rows.set(ValueLayout.ADDRESS, offset + NAME_OFFSET, nameSegment);
		rows.set(ValueLayout.JAVA_INT, offset + NAME_LEN_OFFSET, bytes.length);
		rows.set(ValueLayout.JAVA_INT, offset + SEGMENT_OFFSET, segment);
		rows.set(ValueLayout.JAVA_BYTE, offset + DELETED_OFFSET, (byte) (deleted ? 1 : 0));
	}

	private void check(int rc, String symbol) throws java.io.IOException {
		if (rc == GN_OK) {
			return;
		}
		String message = symbol + " failed (" + rc + ")" +
			(lastError().isEmpty() ? "" : ": " + lastError());
		switch (rc) {
			case GN_E_ILLEGAL_ARG:
				throw new IllegalArgumentException(message);
			case GN_E_ILLEGAL_STATE:
				throw new IllegalStateException(message);
			default:
				throw new java.io.IOException(message);
		}
	}

	private String lastError() {
		try {
			MemorySegment pointer = (MemorySegment) lastErrorH.invokeExact();
			if (pointer == null || pointer.address() == 0) {
				return "";
			}
			MemorySegment text = pointer.reinterpret(4096);
			int length = 0;
			while (length < 4096 && text.get(ValueLayout.JAVA_BYTE, length) != 0) {
				++length;
			}
			return new String(text.asSlice(0, length).toArray(ValueLayout.JAVA_BYTE),
				StandardCharsets.UTF_8);
		}
		catch (Throwable t) {
			return "";
		}
	}

	private static long align(long value, long alignment) {
		return (value + alignment - 1) / alignment * alignment;
	}

	private static final class Loader {
		@SuppressWarnings("unused")
		private final Arena arena;
		private final NativeA13Write client;
		private final MethodHandle putEntriesH;
		private final MethodHandle appendEntryH;
		private final MethodHandle lastErrorH;

		Loader(Arena arena, MethodHandle putEntriesH, MethodHandle appendEntryH,
				MethodHandle lastErrorH) {
			this.arena = arena;
			this.putEntriesH = putEntriesH;
			this.appendEntryH = appendEntryH;
			this.lastErrorH = lastErrorH;
			this.client = new NativeA13Write(this);
		}
	}
}
