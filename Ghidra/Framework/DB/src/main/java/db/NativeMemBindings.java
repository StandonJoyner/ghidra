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
import java.lang.foreign.*;
import java.lang.invoke.MethodHandle;
import java.nio.file.Path;

/**
 * C2h: additive binding of the memory metadata sources the kernel needs to derive
 * FileBytes layer records and mapped sub-block records itself (DA192).
 * <p>
 * This class owns only the FFM details of the single new export, while
 * {@code MemoryBlockDB}'s shell keeps its pre-existing image push.
 * <p>
 * T2 ABI #2: the export takes one size-versioned {@code gn_mem_sources}
 * descriptor (48 bytes, 8-byte aligned) instead of eight positional arguments.
 * The layout below is the wire contract: {@code size} at offset 0, then the two
 * roots, the snapshot length/pointer, the two id lengths and the two id
 * pointers, with no implicit padding.
 */
public final class NativeMemBindings {

	private static final String DLL_NAME = "ghidra_native.dll";

	private static final MemoryLayout SOURCES_LAYOUT = MemoryLayout.structLayout(
		ValueLayout.JAVA_INT.withName("size"),
		ValueLayout.JAVA_INT.withName("subs_root"),
		ValueLayout.JAVA_INT.withName("file_bytes_root"),
		ValueLayout.JAVA_INT.withName("addr_blob_len"),
		ValueLayout.ADDRESS.withName("addr_blob"),
		ValueLayout.JAVA_INT.withName("space_ids_len"),
		ValueLayout.JAVA_INT.withName("special_ids_len"),
		ValueLayout.ADDRESS.withName("space_ids"),
		ValueLayout.ADDRESS.withName("special_ids"));

	private static final long SIZE = offset("size");
	private static final long SUBS_ROOT = offset("subs_root");
	private static final long FILE_BYTES_ROOT = offset("file_bytes_root");
	private static final long ADDR_BLOB_LEN = offset("addr_blob_len");
	private static final long ADDR_BLOB = offset("addr_blob");
	private static final long SPACE_IDS_LEN = offset("space_ids_len");
	private static final long SPECIAL_IDS_LEN = offset("special_ids_len");
	private static final long SPACE_IDS = offset("space_ids");
	private static final long SPECIAL_IDS = offset("special_ids");

	private static volatile MethodHandle memBindSources;
	private static volatile boolean loadAttempted;
	private static volatile Arena libraryArena;

	private NativeMemBindings() {
	}

	private static long offset(String field) {
		return SOURCES_LAYOUT.byteOffset(MemoryLayout.PathElement.groupElement(field));
	}

	private static synchronized void ensureLoaded() {
		if (loadAttempted) {
			return;
		}
		loadAttempted = true;
		try {
			File dll = NativeDll.locate(DLL_NAME);
			if (dll == null) {
				return;
			}
			Arena arena = Arena.ofShared();
			Path path = dll.toPath();
			SymbolLookup symbols = SymbolLookup.libraryLookup(path, arena);
			FunctionDescriptor descriptor = FunctionDescriptor.of(ValueLayout.JAVA_INT,
				ValueLayout.JAVA_LONG, ValueLayout.ADDRESS);
			MethodHandle handle = NativeDll.bind(symbols, "gn_mem_bind_sources", descriptor);
			libraryArena = arena;
			memBindSources = handle;
		}
		catch (Throwable t) {
			// No binding means the kernel keeps its previous behaviour exactly:
			// no mirror records are derived.  The Java read path still answers.
		}
	}

	/**
	 * Binds the current metadata roots and address-map snapshot to the kernel
	 * for one native buffer manager.
	 *
	 * @param manager native buffer manager handle
	 * @param subsRoot root buffer id of the V3 sub-block table
	 * @param fileBytesRoot root buffer id of the File Bytes table, or -1
	 * @param addressSnapshot little-endian address-map snapshot, or null
	 * @param spaceIds rank-indexed Java address space ids
	 * @param specialIds the seven special-space ids the kernel's decode needs
	 * @return true if the kernel accepted the binding
	 */
	public static boolean bindSources(long manager, int subsRoot, int fileBytesRoot,
			byte[] addressSnapshot, int[] spaceIds, int[] specialIds) {
		ensureLoaded();
		MethodHandle handle = memBindSources;
		if (handle == null) {
			return false;
		}
		byte[] blob = addressSnapshot == null ? new byte[0] : addressSnapshot;
		int[] spaces = spaceIds == null ? new int[0] : spaceIds;
		int[] special = specialIds == null ? new int[0] : specialIds;
		try (Arena arena = Arena.ofConfined()) {
			MemorySegment blobSeg = MemorySegment.NULL;
			if (blob.length != 0) {
				blobSeg = arena.allocate(blob.length);
				blobSeg.copyFrom(MemorySegment.ofArray(blob));
			}
			MemorySegment spacesSeg = MemorySegment.NULL;
			if (spaces.length != 0) {
				spacesSeg = arena.allocate(ValueLayout.JAVA_INT, spaces.length);
				spacesSeg.copyFrom(MemorySegment.ofArray(spaces));
			}
			MemorySegment specialSeg = MemorySegment.NULL;
			if (special.length != 0) {
				specialSeg = arena.allocate(ValueLayout.JAVA_INT, special.length);
				specialSeg.copyFrom(MemorySegment.ofArray(special));
			}
			MemorySegment struct = arena.allocate(SOURCES_LAYOUT);
			struct.set(ValueLayout.JAVA_INT, SIZE, (int) SOURCES_LAYOUT.byteSize());
			struct.set(ValueLayout.JAVA_INT, SUBS_ROOT, subsRoot);
			struct.set(ValueLayout.JAVA_INT, FILE_BYTES_ROOT, fileBytesRoot);
			struct.set(ValueLayout.JAVA_INT, ADDR_BLOB_LEN, blob.length);
			struct.set(ValueLayout.ADDRESS, ADDR_BLOB, blobSeg);
			struct.set(ValueLayout.JAVA_INT, SPACE_IDS_LEN, spaces.length);
			struct.set(ValueLayout.JAVA_INT, SPECIAL_IDS_LEN, special.length);
			struct.set(ValueLayout.ADDRESS, SPACE_IDS, spacesSeg);
			struct.set(ValueLayout.ADDRESS, SPECIAL_IDS, specialSeg);
			int status = (int) handle.invokeExact(manager, struct);
			return status == 0;
		}
		catch (Throwable t) {
			return false;
		}
	}
}
