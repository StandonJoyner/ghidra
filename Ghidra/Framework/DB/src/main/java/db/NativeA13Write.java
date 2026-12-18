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
 * LS-4 A13 W2: FFM client for the kernel's {@code File Bytes} row create
 * ({@code gn_fb_append_row}).
 * <p>
 * The kernel validates the five V0 column values, allocates the record key and
 * stores the row in one write-locked step, so two concurrent creates can not
 * receive the same key. Chain-buffer creation, {@code refresh} and deletion stay
 * in Java; this class only replaces the {@code SCHEMA.createRecord(table.getKey())}
 * + {@code table.putRecord} pair of {@code FileBytesAdapterV0.createFileBytes}.
 * <p>
 * The feature is gated by {@code ghidra.db.nativeA13Write.enabled} (default
 * false). Switch off keeps the Java path unchanged. Switch on is explicit
 * failure when the DLL, its build id or a symbol is unavailable: there is no
 * silent Java fallback, which would turn a missing kernel into a false pass.
 */
public final class NativeA13Write {

	private static final String DLL_NAME = "ghidra_native.dll";
	private static final String ENABLED_PROP = "ghidra.db.nativeA13Write.enabled";
	private static final String BUILD_ID_RESOURCE = "/ghidra_native_build.properties";
	private static final int EXPECTED_MAJOR = 1;

	private static final int GN_OK = 0;
	private static final int GN_E_IO = -1;
	private static final int GN_E_CLOSED = -3;
	private static final int GN_E_ILLEGAL_ARG = -4;
	private static final int GN_E_ILLEGAL_STATE = -7;
	private static final int GN_E_BAD_HANDLE = -100;
	private static final int GN_E_INTERNAL = -101;
	private static final int GN_E_ABI = -102;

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

	/** Resolved lazily so a switch-off process never maps the DLL. */
	private static volatile Loader loader;
	private static volatile boolean loadAttempted;

	private NativeA13Write() {
		// static only
	}

	/** @return true when the feature switch is on (the DLL may still be absent) */
	public static boolean isRequested() {
		return Boolean.getBoolean(ENABLED_PROP);
	}

	/**
	 * @return true when the switch is on and the kernel DLL, build id and the
	 *         create symbol all resolved
	 */
	public static boolean isAvailable() {
		return isRequested() && loader() != null;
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
	 * @throws IllegalStateException for a key collision (a create never replaces)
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
			int rc;
			try {
				rc = (int) loader.append.invokeExact(tableHandle, row, outKey, outInserted);
			}
			catch (Throwable t) {
				throw new IOException("gn_fb_append_row failed: " + t, t);
			}
			check(rc, loader, "gn_fb_append_row");
			if (outInserted.get(ValueLayout.JAVA_BYTE, 0) != 1) {
				throw new IllegalStateException("gn_fb_append_row reported a replace, not a create");
			}
			return outKey.get(ValueLayout.JAVA_LONG, 0);
		}
	}

	private static MemorySegment allocateIds(Arena arena, int[] ids) {
		if (ids.length == 0) {
			return MemorySegment.NULL;
		}
		MemorySegment segment = arena.allocate(ValueLayout.JAVA_INT, ids.length);
		MemorySegment.copy(ids, 0, segment, ValueLayout.JAVA_INT, 0, ids.length);
		return segment;
	}

	private static void check(int rc, Loader loader, String operation) throws IOException {
		switch (rc) {
			case GN_OK:
				return;
			case GN_E_ILLEGAL_ARG:
				throw new IllegalArgumentException(operation + " rejected: " + loader.lastError());
			case GN_E_ILLEGAL_STATE:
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

	private static long offset(String field) {
		return ROW_LAYOUT.byteOffset(PathElement.groupElement(field));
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
				Msg.debug(NativeA13Write.class, "native A13 write: DLL not found");
				return null;
			}
			if (!NativeDll.verifyBuildId(dll, BUILD_ID_RESOURCE)) {
				Msg.debug(NativeA13Write.class,
					"native A13 write: build-id mismatch for " + dll);
				return null;
			}
			arena = Arena.ofShared();
			SymbolLookup symbols = SymbolLookup.libraryLookup(dll.toPath(), arena);
			MethodHandle abi = NativeDll.bind(symbols, "gn_abi_version",
				FunctionDescriptor.of(ValueLayout.JAVA_INT));
			int version = (int) abi.invokeExact();
			if ((version >>> 16) != EXPECTED_MAJOR) {
				Msg.debug(NativeA13Write.class, "native A13 write: wrong ABI 0x" +
					Integer.toHexString(version) + " in " + dll);
				arena.close();
				return null;
			}
			MethodHandle append = NativeDll.bind(symbols, "gn_fb_append_row",
				FunctionDescriptor.of(ValueLayout.JAVA_INT, ValueLayout.JAVA_LONG,
					ValueLayout.ADDRESS, ValueLayout.ADDRESS, ValueLayout.ADDRESS));
			MethodHandle lastError = NativeDll.bind(symbols, "gn_last_error",
				FunctionDescriptor.of(ValueLayout.ADDRESS));
			Loader created = new Loader(arena, append, lastError);
			Msg.info(NativeA13Write.class, "native A13 write ACTIVE dll=" +
				dll.getAbsolutePath() + " abi=0x" + Integer.toHexString(version));
			return created;
		}
		catch (Throwable t) {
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

		private final Arena arena;
		private final MethodHandle append;
		private final MethodHandle lastError;

		Loader(Arena arena, MethodHandle append, MethodHandle lastError) {
			this.arena = arena;
			this.append = append;
			this.lastError = lastError;
		}

		String lastError() {
			try {
				MemorySegment pointer = (MemorySegment) lastError.invokeExact();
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
