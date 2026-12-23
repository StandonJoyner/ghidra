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
import java.io.IOException;
import java.lang.foreign.Arena;
import java.lang.foreign.FunctionDescriptor;
import java.lang.foreign.MemoryLayout;
import java.lang.foreign.MemoryLayout.PathElement;
import java.lang.foreign.MemorySegment;
import java.lang.foreign.SymbolLookup;
import java.lang.foreign.ValueLayout;
import java.lang.invoke.MethodHandle;
import java.nio.charset.StandardCharsets;

import ghidra.util.Msg;

/**
 * FFM client for the LS-4 A13 row-write exports (DA179 W1 + W2).
 * <p>
 * W1 ({@code gn_addr_map_put_entries} / {@code gn_addr_map_append_entry}): this
 * class owns no address-map semantics. It forwards already-computed
 * {@code Space Name} / {@code Segment} / {@code Deleted} values to the kernel,
 * which owns the row body codec, the dense {@code 0..count-1} key rule of
 * {@code setEntries}, the explicit-key append rule of {@code addBaseAddress} and
 * the batch rollback. The Java adapter keeps the naming rule, the
 * {@code Address} construction and the base-address array bookkeeping.
 * <p>
 * W2 ({@code gn_fb_append_row}): the kernel validates the five V0 column
 * values, allocates the record key and stores the row in one write-locked step,
 * so two concurrent creates can not receive the same key. Chain-buffer
 * creation, {@code refresh} and deletion stay in Java; {@link #appendFileBytes}
 * only replaces the {@code SCHEMA.createRecord(table.getKey())} +
 * {@code table.putRecord} pair of {@code FileBytesAdapterV0.createFileBytes}.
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
	/**
	 * Minor the A13 signatures need. T2 (#1) appended {@code out_root} to all
	 * three exports at minor 6 without bumping {@code GN_ABI_VERSION}, so the
	 * check is a floor ({@code minor >= 6}), not equality: a later append-only
	 * minor stays compatible as long as the build id matches.
	 */
	private static final int EXPECTED_MINOR = 6;

	private static final int GN_OK = 0;
	private static final int GN_E_IO = -1;
	private static final int GN_E_CLOSED = -3;
	private static final int GN_E_ILLEGAL_ARG = -4;
	private static final int GN_E_ILLEGAL_STATE = -7;
	private static final int GN_E_DUPLICATE_KEY = -12;
	private static final int GN_E_NOT_EMPTY = -13;
	private static final int GN_E_ROW_INVALID = -14;
	private static final int GN_E_INVALID_KEY = -15;
	private static final int GN_E_BAD_HANDLE = -100;
	private static final int GN_E_INTERNAL = -101;
	private static final int GN_E_ABI = -102;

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

	/**
	 * {@code gn_file_bytes_row_v0}: pointer, int, (pad), long, long, pointer,
	 * int, (pad), pointer, int, (pad). The trailing padding keeps the struct's
	 * 8-byte alignment and size (64 bytes).
	 */
	private static final MemoryLayout ROW_LAYOUT = MemoryLayout.structLayout(
		ValueLayout.ADDRESS.withName("filename_utf8"),
		ValueLayout.JAVA_INT.withName("filename_len"),
		MemoryLayout.paddingLayout(4),
		ValueLayout.JAVA_LONG.withName("offset"),
		ValueLayout.JAVA_LONG.withName("size"),
		ValueLayout.ADDRESS.withName("chain_ids"),
		ValueLayout.JAVA_INT.withName("chain_count"),
		MemoryLayout.paddingLayout(4),
		ValueLayout.ADDRESS.withName("layered_ids"),
		ValueLayout.JAVA_INT.withName("layered_count"),
		MemoryLayout.paddingLayout(4));

	private static final long NAME_PTR = offset("filename_utf8");
	private static final long NAME_LEN = offset("filename_len");
	private static final long OFFSET = offset("offset");
	private static final long SIZE = offset("size");
	private static final long CHAIN_PTR = offset("chain_ids");
	private static final long CHAIN_COUNT = offset("chain_count");
	private static final long LAYERED_PTR = offset("layered_ids");
	private static final long LAYERED_COUNT = offset("layered_count");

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

	/**
	 * @return true when the switch is on and the kernel DLL, build id and the
	 *         create symbol all resolved
	 */
	public static boolean isAvailable() {
		return isRequested() && loader() != null;
	}

	/**
	 * Write one dense {@code 0..count-1} batch into an empty {@code ADDRESS MAP}
	 * table ({@code AddressMapDBAdapterV1.setEntries}).
	 * <p>
	 * The kernel's {@code out_root} is adopted by the table <em>before</em>
	 * {@code check} so that even a failed call leaves the master record naming
	 * the tree the kernel actually has (a rolled-back batch reports its
	 * post-rollback root).
	 * @param table the address-map table
	 * @param names {@code Space Name} values, one per row
	 * @param segments {@code Segment} values, one per row
	 * @param deleted {@code Deleted} values, one per row
	 * @throws IllegalArgumentException a null or over-long name, or a kernel -4/-14
	 * @throws IllegalStateException the table is not empty (-13) or a key exists
	 *         (-12)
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
			MemorySegment outRoot = arena.allocate(ValueLayout.JAVA_LONG);
			int rc =
				(int) putEntriesH.invokeExact(tableHandle, rows, names.length, outWritten,
					outRoot);
			adoptRoot(table, rc, outRoot);
			check(rc, "gn_addr_map_put_entries");
			// The kernel writes the dense keys 0..n-1 under one lock and persists
			// the last one in master column 7. The shell's TableRecord mirror is
			// only raised by putRecord, so without this a save rewrites the dirty
			// master record with the stale mark and a reopen reuses a key.
			if (names.length > 0) {
				table.updateMaxKeyFromNative(names.length - 1);
			}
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
	 * @throws IllegalArgumentException a negative key (-15), a null or over-long
	 *         name, or a kernel -4/-14
	 * @throws IllegalStateException the key already exists (-12)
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
			MemorySegment outRoot = arena.allocate(ValueLayout.JAVA_LONG);
			int rc = (int) appendEntryH.invokeExact(tableHandle, row, key, outKey, outInserted,
				outRoot);
			adoptRoot(table, rc, outRoot);
			check(rc, "gn_addr_map_append_entry");
			long writtenKey = outKey.get(ValueLayout.JAVA_LONG, 0);
			// The kernel raised and persisted the mark for this row (master column
			// 7). Adopt it so the save's master flush can not write the stale value
			// back and the next open can not reuse the key.
			table.updateMaxKeyFromNative(writtenKey);
			return writtenKey;
		}
		catch (java.io.IOException | RuntimeException e) {
			throw e;
		}
		catch (Throwable t) {
			throw new IllegalStateException("gn_addr_map_append_entry: " + t, t);
		}
	}

	/**
	 * Create one {@code File Bytes} row through the kernel.
	 * @param table the {@code File Bytes} table (must use the native backend)
	 * @param filename file name, encoded as UTF-8 by the kernel row codec
	 * @param offset the file's offset column
	 * @param size the file's size column
	 * @param chainIds original chain buffer ids, one per layer
	 * @param layeredIds layered chain buffer ids, same count as {@code chainIds}
	 * @return the allocated record key
	 * @throws IOException if the table is not native, the write fails or the row
	 *           can not be read back
	 * @throws IllegalArgumentException for a descriptor the kernel refuses
	 *           (-4) or a column it refuses (-14)
	 * @throws IllegalStateException for a key collision (-12; a create never
	 *           replaces)
	 * @throws UnsupportedOperationException when the switch is on but the kernel
	 *           is unavailable
	 */
	public static long appendFileBytes(Table table, String filename, long offset, long size,
			int[] chainIds, int[] layeredIds) throws IOException {
		if (!isRequested()) {
			throw new IllegalStateException(
				"native A13 write path called with " + ENABLED_PROP + " off");
		}
		Loader loader = loader();
		if (loader == null) {
			throw new UnsupportedOperationException("native A13 write path requested by " +
				ENABLED_PROP + " but " + DLL_NAME +
				" (build id / gn_fb_append_row) is unavailable; refusing to fall back to Java");
		}
		if (table == null || filename == null || chainIds == null || layeredIds == null) {
			throw new IllegalArgumentException("null table, filename or buffer id array");
		}
		long tableHandle = table.nativeProjectionHandle();
		if (tableHandle == 0) {
			throw new IOException("File Bytes table has no native backend; " + ENABLED_PROP +
				" requires one");
		}

		byte[] name = filename.getBytes(StandardCharsets.UTF_8);
		try (Arena arena = Arena.ofConfined()) {
			MemorySegment row = arena.allocate(ROW_LAYOUT);
			MemorySegment nameSegment = MemorySegment.NULL;
			if (name.length > 0) {
				nameSegment = arena.allocate(name.length, 1);
				MemorySegment.copy(name, 0, nameSegment, ValueLayout.JAVA_BYTE, 0, name.length);
			}
			MemorySegment chainSegment = allocateIds(arena, chainIds);
			MemorySegment layeredSegment = allocateIds(arena, layeredIds);

			row.set(ValueLayout.ADDRESS, NAME_PTR, nameSegment);
			row.set(ValueLayout.JAVA_INT, NAME_LEN, name.length);
			row.set(ValueLayout.JAVA_LONG, OFFSET, offset);
			row.set(ValueLayout.JAVA_LONG, SIZE, size);
			row.set(ValueLayout.ADDRESS, CHAIN_PTR, chainSegment);
			row.set(ValueLayout.JAVA_INT, CHAIN_COUNT, chainIds.length);
			row.set(ValueLayout.ADDRESS, LAYERED_PTR, layeredSegment);
			row.set(ValueLayout.JAVA_INT, LAYERED_COUNT, layeredIds.length);

			MemorySegment outKey = arena.allocate(ValueLayout.JAVA_LONG);
			MemorySegment outInserted = arena.allocate(ValueLayout.JAVA_BYTE);
			MemorySegment outRoot = arena.allocate(ValueLayout.JAVA_LONG);
			int rc;
			try {
				rc = (int) loader.append.invokeExact(tableHandle, row, outKey, outInserted,
					outRoot);
			}
			catch (Throwable t) {
				throw new IOException("gn_fb_append_row failed: " + t, t);
			}
			adoptRoot(table, rc, outRoot);
			check(rc, loader, "gn_fb_append_row");
			if (outInserted.get(ValueLayout.JAVA_BYTE, 0) != 1) {
				throw new IllegalStateException("gn_fb_append_row reported a replace, not a create");
			}
			long writtenKey = outKey.get(ValueLayout.JAVA_LONG, 0);
			// The kernel raised and persisted the mark for this row (master column
			// 7). Adopt it so the save's master flush can not write the stale value
			// back and the next open can not reuse the key.
			table.updateMaxKeyFromNative(writtenKey);
			return writtenKey;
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

	private static MemorySegment allocateIds(Arena arena, int[] ids) {
		if (ids.length == 0) {
			return MemorySegment.NULL;
		}
		MemorySegment segment = arena.allocate(ValueLayout.JAVA_INT, ids.length);
		MemorySegment.copy(ids, 0, segment, ValueLayout.JAVA_INT, 0, ids.length);
		return segment;
	}

	/**
	 * Adopt the root the kernel published through {@code out_root}.
	 * <p>
	 * Called before {@code check} on purpose: a call that failed after writing
	 * (a rolled-back batch) reports the post-rollback root, so the master record
	 * must follow it even though the call throws. A bad handle is fail-closed
	 * with {@code -1} and is not adopted; a bad ABI never reaches a call.
	 * @param table the table the write belongs to
	 * @param rc the kernel return code
	 * @param outRoot the {@code int64_t *out_root} cell
	 */
	private static void adoptRoot(Table table, int rc, MemorySegment outRoot) {
		if (rc != GN_E_BAD_HANDLE && rc != GN_E_ABI) {
			table.updateRootBufferIdFromNative((int) outRoot.get(ValueLayout.JAVA_LONG, 0));
		}
	}

	private void check(int rc, String symbol) throws java.io.IOException {
		if (rc == GN_OK) {
			return;
		}
		String message = symbol + " failed (" + rc + ")" +
			(lastError().isEmpty() ? "" : ": " + lastError());
		switch (rc) {
			case GN_E_ILLEGAL_ARG:
			case GN_E_ROW_INVALID:
			case GN_E_INVALID_KEY:
				throw new IllegalArgumentException(message);
			case GN_E_ILLEGAL_STATE:
			case GN_E_DUPLICATE_KEY:
			case GN_E_NOT_EMPTY:
				throw new IllegalStateException(message);
			default:
				throw new java.io.IOException(message);
		}
	}

	private static void check(int rc, Loader loader, String operation) throws IOException {
		switch (rc) {
			case GN_OK:
				return;
			case GN_E_ILLEGAL_ARG:
			case GN_E_ROW_INVALID:
			case GN_E_INVALID_KEY:
				throw new IllegalArgumentException(operation + " rejected: " + loader.lastError());
			case GN_E_ILLEGAL_STATE:
			case GN_E_DUPLICATE_KEY:
			case GN_E_NOT_EMPTY:
				throw new IllegalStateException(operation + " rejected: " + loader.lastError());
			case GN_E_IO:
			case GN_E_CLOSED:
			case GN_E_BAD_HANDLE:
			case GN_E_INTERNAL:
			case GN_E_ABI:
				throw new IOException(operation + " failed (" + rc + "): " + loader.lastError());
			default:
				throw new IOException(operation + " failed (" + rc + "): " + loader.lastError());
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

	private static long offset(String field) {
		return ROW_LAYOUT.byteOffset(PathElement.groupElement(field));
	}

	private static long align(long value, long alignment) {
		return (value + alignment - 1) / alignment * alignment;
	}

	/**
	 * @return the loaded client, or null when the DLL is absent, its build id
	 *         differs or {@code gn_fb_append_row} is missing
	 */
	private static Loader loader() {
		Loader current = loader;
		if (current != null) {
			return current;
		}
		synchronized (NativeA13Write.class) {
			if (loader == null && !loadAttempted) {
				loadAttempted = true;
				loader = load();
			}
			return loader;
		}
	}

	private static Loader load() {
		Arena arena = null;
		try {
			File dll = NativeDll.locate(DLL_NAME);
			if (dll == null) {
				loadFailure = "DLL not found";
				Msg.debug(NativeA13Write.class, "native A13 write: DLL not found");
				return null;
			}
			if (!NativeDll.verifyBuildId(dll, BUILD_ID_RESOURCE)) {
				loadFailure = "build-id mismatch for " + dll;
				Msg.debug(NativeA13Write.class,
					"native A13 write: build-id mismatch for " + dll);
				return null;
			}
			arena = Arena.ofShared();
			SymbolLookup symbols = SymbolLookup.libraryLookup(dll.toPath(), arena);
			MethodHandle abiH = NativeDll.bind(symbols, "gn_abi_version",
				FunctionDescriptor.of(ValueLayout.JAVA_INT));
			int abi = (int) abiH.invokeExact();
			int major = abi >>> 16;
			int minor = abi & 0xffff;
			if (major != EXPECTED_MAJOR || minor < EXPECTED_MINOR) {
				loadFailure = "wrong ABI 0x" + Integer.toHexString(abi) + " in " + dll;
				Msg.debug(NativeA13Write.class, "native A13 write: wrong ABI 0x" +
					Integer.toHexString(abi) + " in " + dll);
				arena.close();
				return null;
			}
			Loader loaded = new Loader(arena,
				NativeDll.bind(symbols, "gn_addr_map_put_entries",
					FunctionDescriptor.of(ValueLayout.JAVA_INT, ValueLayout.JAVA_LONG,
						ValueLayout.ADDRESS, ValueLayout.JAVA_INT, ValueLayout.ADDRESS,
						ValueLayout.ADDRESS)),
				NativeDll.bind(symbols, "gn_addr_map_append_entry",
					FunctionDescriptor.of(ValueLayout.JAVA_INT, ValueLayout.JAVA_LONG,
						ValueLayout.ADDRESS, ValueLayout.JAVA_LONG, ValueLayout.ADDRESS,
						ValueLayout.ADDRESS, ValueLayout.ADDRESS)),
				NativeDll.bind(symbols, "gn_fb_append_row",
					FunctionDescriptor.of(ValueLayout.JAVA_INT, ValueLayout.JAVA_LONG,
						ValueLayout.ADDRESS, ValueLayout.ADDRESS, ValueLayout.ADDRESS,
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

	private static final class Loader {
		@SuppressWarnings("unused")
		private final Arena arena;
		private final NativeA13Write client;
		private final MethodHandle putEntriesH;
		private final MethodHandle appendEntryH;
		private final MethodHandle append;
		private final MethodHandle lastErrorH;

		Loader(Arena arena, MethodHandle putEntriesH, MethodHandle appendEntryH,
				MethodHandle append, MethodHandle lastErrorH) {
			this.arena = arena;
			this.putEntriesH = putEntriesH;
			this.appendEntryH = appendEntryH;
			this.append = append;
			this.lastErrorH = lastErrorH;
			this.client = new NativeA13Write(this);
		}

		String lastError() {
			try {
				MemorySegment pointer = (MemorySegment) lastErrorH.invokeExact();
				if (pointer.address() == 0) {
					return "";
				}
				return pointer.reinterpret(Long.MAX_VALUE).getString(0);
			}
			catch (Throwable t) {
				return "";
			}
		}
	}
}
