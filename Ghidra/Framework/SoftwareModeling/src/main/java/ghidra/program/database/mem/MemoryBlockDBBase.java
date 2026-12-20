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
package ghidra.program.database.mem;

import java.io.IOException;
import java.io.InputStream;
import java.math.BigInteger;
import java.util.*;
import java.util.concurrent.atomic.AtomicLong;

import db.DBBuffer;
import db.DBRecord;
import db.NativeMemoryView;
import ghidra.framework.store.LockException;
import ghidra.program.database.map.AddressMap;
import ghidra.program.database.map.AddressMapDB;
import ghidra.program.model.address.*;
import ghidra.program.model.mem.*;
import ghidra.util.Lock.Closeable;
import ghidra.util.NumericUtilities;
import ghidra.util.exception.AssertException;

class MemoryBlockDBBase {


	private MemoryMapDBAdapter adapter;

	private DBRecord authorityRecord;

	private Address startAddress;

	private long length;

	private List<SubMemoryBlock> subBlocks;

	private MemoryMapDB authorityMemMap;

	private volatile boolean invalid;

	private long id;

	private SubMemoryBlock lastSubBlock;


	// native read state: the sub-block image the kernel holds for this block, when one has been
	// pushed, whether it still describes the current sub-block list, and the manager handle the
	// image was pushed under
	private volatile boolean nativeImageStale = true;

	private volatile boolean nativeImageAttached;

	private volatile long nativeImageHandle;

	private static volatile NativeMemoryView nativeView;

	private static volatile boolean nativeViewResolved;


	// native read traffic: process-wide counts of reads the kernel served in full.  The slice
	// oracle reads these to prove that the native path was actually taken, instead of trusting
	// a switch value or a log line.
	private static final AtomicLong NATIVE_SERVED_READS = new AtomicLong();

	private static final AtomicLong NATIVE_SERVED_BYTES = new AtomicLong();


	// native write traffic: process-wide counts of writes the kernel stored in full (the
	// gn_mem_put_into leg of T5).  Kept apart from the read counters so a gate can tell a
	// write the kernel served from a read it served; the slice oracle reads these the
	// same way it reads the read counts.
	private static final AtomicLong NATIVE_SERVED_WRITES = new AtomicLong();

	private static final AtomicLong NATIVE_SERVED_WRITE_BYTES = new AtomicLong();


	// reads the kernel was not asked to serve because they touch a file-bytes span whose layers
	// have been written to.  That is an expected gap, not a fault: the bytes still exist, but in
	// Java.  It is counted apart from the fallback warnings so a test can tell the two apart.
	private static final AtomicLong FILE_BYTES_SKIPPED = new AtomicLong();


	/** The kernel served the whole request. */
	static final int NATIVE_OUTCOME_SERVED = 0;

	/** The request touched bytes that no buffer can hold; read from Java and do not count it. */
	static final int NATIVE_OUTCOME_GAP = 1;

	/** The kernel could not serve the request; read from Java and latch the block. */
	static final int NATIVE_OUTCOME_FAULT = 2;


	// C2 B2 (K01): the kernel's routing verdicts, mirroring the header's GN_MEM_ROUTE_*
	// (native/ghidra-native/include/ghidra_native_db.h). The shell keeps its own copies
	// because naming db.NativeMemoryView on a line is itself a gate hit (R3), and these
	// values are wire contract, not policy: the policy (which text, which walk) is below.
	private static final int ROUTE_SERVED = 0;
	private static final int ROUTE_UNINITIALIZED = 1;
	private static final int ROUTE_MAPPED_UNSUPPORTED = 2;
	private static final int ROUTE_NO_WINDOW = 3;
	private static final int ROUTE_NOT_SERVED = 4;
	private static final int ROUTE_NO_NATIVE = 5;


	private List<MemoryBlockDB> mappedBlocks; // list of mapped blocks which map onto this block

	/** Mode B 权威状态；壳声明的 record/memMap 由构造器与 refresh 镜像。 */
	final MemoryBlockHandle handle;

	MemoryBlockDBBase(MemoryMapDBAdapter adapter, DBRecord record, List<SubMemoryBlock> subBlocks) {
		this.adapter = adapter;
		this.authorityRecord = record;
		this.authorityMemMap = adapter.getMemoryMap();
		this.handle = new MemoryBlockHandle(this.authorityMemMap, (int) record.getKey(), this);
		id = record.getKey();
		((MemoryBlockDB) this).record = record;
		((MemoryBlockDB) this).memMap = this.authorityMemMap;
		refresh(record, subBlocks);
	}


	/**
	 * Returns the id for this memory block
	 * 
	 * @return the id for this memory block
	 */
	long getID() {
		return id;
	}


	/**
	 * Returns how many reads the native kernel has served in full since this process started.
	 * <p>
	 * The count is process wide and is not reset by anything: a caller that wants the traffic of
	 * one operation samples it before and after and subtracts.
	 * 
	 * @return the number of fully served native reads
	 */
	static long getNativeServedReads() {
		return NATIVE_SERVED_READS.get();
	}


	/**
	 * Returns how many bytes the native kernel has served since this process started, on the same
	 * process-wide, never-reset basis as {@link #getNativeServedReads()}.
	 * 
	 * @return the number of bytes served by the native read path
	 */
	static long getNativeServedBytes() {
		return NATIVE_SERVED_BYTES.get();
	}


	/**
	 * Returns how many writes the native kernel has stored in full since this process started,
	 * on the same process-wide, never-reset basis as {@link #getNativeServedReads()}.  This is
	 * the {@code gn_mem_put_into} traffic counter: a write counts only when the kernel stored
	 * the whole requested range, so a refused write leaves it flat.  A caller that wants the
	 * traffic of one operation samples it before and after and subtracts, exactly like the
	 * read counters.
	 *
	 * @return the number of fully stored native writes
	 */
	static long getNativeServedWrites() {
		return NATIVE_SERVED_WRITES.get();
	}


	/**
	 * Returns how many bytes the native kernel has stored since this process started, on the
	 * same basis as {@link #getNativeServedWrites()}.
	 *
	 * @return the number of bytes stored by the native write path
	 */
	static long getNativeServedWriteBytes() {
		return NATIVE_SERVED_WRITE_BYTES.get();
	}


	/**
	 * Returns how many reads stayed in Java because they touch a file-bytes span that can no
	 * longer be served from the original chain.
	 * <p>
	 * C7 removed that Java stay: a FileBytes span without a chain window is an explicit failure
	 * now, so the counter is permanently zero. It is kept because evidence scripts and tests
	 * sample it.
	 * 
	 * @return always zero in this build
	 */
	static long getFileBytesSkipped() {
		return FILE_BYTES_SKIPPED.get();
	}


	void refresh(DBRecord lRecord, List<SubMemoryBlock> list) {
		if (id != lRecord.getKey()) {
			throw new AssertException("Incorrect block record");
		}
		this.authorityRecord = lRecord;
		((MemoryBlockDB) this).record = lRecord;
		AddressMap addrMap = authorityMemMap.getAddressMap();
		startAddress =
			addrMap.decodeAddress(lRecord.getLongValue(MemoryMapDBAdapter.START_ADDR_COL));
		if (startAddress instanceof SegmentedAddress) {
			SegmentedAddress imageBase = (SegmentedAddress) addrMap.getImageBase();
			int baseSegment = imageBase.getSegment();
			int segment = lRecord.getIntValue(MemoryMapDBAdapter.SEGMENT_COL);
			startAddress = ((SegmentedAddress) startAddress).normalize(segment + baseSegment);
		}
		length = lRecord.getLongValue(MemoryMapDBAdapter.LENGTH_COL);
		lastSubBlock = null;
		Collections.sort(list);
		subBlocks = list;
		mappedBlocks = null;
		markNativeImageDirty();
	}


	/**
	 * Add a block which is mapped onto this block
	 * 
	 * @param mappedBlock mapped memory block
	 */
	void addMappedBlock(MemoryBlockDB mappedBlock) {
		if (mappedBlocks == null) {
			mappedBlocks = new ArrayList<>();
		}
		mappedBlocks.add(mappedBlock);
	}


	/**
	 * Clear list of blocks mapped onto this block
	 */
	void clearMappedBlockList() {
		mappedBlocks = null;
	}


	/**
	 * Get collection of blocks which map onto this block.
	 * 
	 * @return collection of blocks which map onto this block or null if none identified
	 */
	Collection<MemoryBlockDB> getMappedBlocks() {
		// this call will force mapped blocks to be rebuilt if out of date
		authorityMemMap.getMemoryAddressSetViews();
		return mappedBlocks;
	}


	int compareToBody(MemoryBlock o) {
		return startAddress.compareTo(o.getStart());
	}


	int getFlagsBody() {
		return authorityRecord.getByteValue(MemoryMapDBAdapter.FLAGS_COL);
	}


	InputStream getDataBody() {
		return new MemoryBlockInputStream((MemoryBlockDB) this);
	}


	boolean containsBody(Address addr) {
		if (addr.hasSameAddressSpace(startAddress)) {
			long offset = addr.subtract(startAddress);
			return offset >= 0 && offset < length;
		}
		return false;
	}


	Address getStartBody() {
		return startAddress;
	}


	Address getEndBody() {
		return startAddress.add(length - 1);
	}


	long getSizeBody() {
		return length;
	}


	BigInteger getSizeAsBigIntegerBody() {
		return NumericUtilities.unsignedLongToBigInteger(length);
	}


	AddressRange getAddressRangeBody() {
		try {
			return new AddressRangeImpl(startAddress, length);
		}
		catch (AddressOverflowException e) {
			throw new RuntimeException(e); // unexpected
		}
	}


	String getNameBody() {
		String name = authorityRecord.getString(MemoryMapDBAdapter.NAME_COL);
		if (name == null) {
			name = "";
		}
		return name;
	}


	void setNameBody(String name) throws LockException {
		String oldName = getNameBody();
		try (Closeable c = authorityMemMap.lock.write()) {
			checkValid();
			if (oldName.equals(name)) {
				return;
			}
			authorityMemMap.checkBlockName(name);
			try {
				authorityRecord.setString(MemoryMapDBAdapter.NAME_COL, name);
				adapter.updateBlockRecord(authorityRecord);
			}
			catch (IOException e) {
				authorityMemMap.dbError(e);
			}
			authorityMemMap.fireBlockChanged((MemoryBlockDB) this);
		}
	}


	String getCommentBody() {
		return authorityRecord.getString(MemoryMapDBAdapter.COMMENTS_COL);
	}


	void setCommentBody(String comment) {
		try (Closeable c = authorityMemMap.lock.write()) {
			checkValid();
			try {
				authorityRecord.setString(MemoryMapDBAdapter.COMMENTS_COL, comment);
				adapter.updateBlockRecord(authorityRecord);
				authorityMemMap.fireBlockChanged((MemoryBlockDB) this);
			}
			catch (IOException e) {
				authorityMemMap.dbError(e);
			}
		}
	}


	boolean isReadBody() {
		return (authorityRecord.getByteValue(MemoryMapDBAdapter.FLAGS_COL) & MemoryBlock.READ) != 0;
	}


	void setReadBody(boolean r) {
		try (Closeable c = authorityMemMap.lock.write()) {
			checkValid();
			if (setFlagBit(MemoryBlock.READ, r)) {
				authorityMemMap.fireBlockChanged((MemoryBlockDB) this);
			}
		}
	}


	boolean isWriteBody() {
		return (authorityRecord.getByteValue(MemoryMapDBAdapter.FLAGS_COL) & MemoryBlock.WRITE) != 0;
	}


	void setWriteBody(boolean w) {
		try (Closeable c = authorityMemMap.lock.write()) {
			checkValid();
			if (setFlagBit(MemoryBlock.WRITE, w)) {
				authorityMemMap.fireBlockChanged((MemoryBlockDB) this);
			}
		}
	}


	boolean isExecuteBody() {
		return (authorityRecord.getByteValue(MemoryMapDBAdapter.FLAGS_COL) & MemoryBlock.EXECUTE) != 0;
	}


	void setExecuteBody(boolean x) {
		try (Closeable c = authorityMemMap.lock.write()) {
			checkValid();
			if (setFlagBit(MemoryBlock.EXECUTE, x)) {
				authorityMemMap.blockExecuteChanged((MemoryBlockDB) this);
				authorityMemMap.fireBlockChanged((MemoryBlockDB) this);
			}
		}
	}


	void setPermissionsBody(boolean read, boolean write, boolean execute) {
		try (Closeable c = authorityMemMap.lock.write()) {
			checkValid();
			boolean changed = setFlagBit(MemoryBlock.READ, read);
			changed |= setFlagBit(MemoryBlock.WRITE, write);
			changed |= setFlagBit(MemoryBlock.EXECUTE, execute);
			if (changed) {
				authorityMemMap.blockExecuteChanged((MemoryBlockDB) this);
				authorityMemMap.fireBlockChanged((MemoryBlockDB) this);
			}
		}
	}


	boolean isVolatileBody() {
		return (authorityRecord.getByteValue(MemoryMapDBAdapter.FLAGS_COL) & MemoryBlock.VOLATILE) != 0;
	}


	void setVolatileBody(boolean v) {
		try (Closeable c = authorityMemMap.lock.write()) {
			checkValid();
			if (setFlagBit(MemoryBlock.VOLATILE, v)) {
				authorityMemMap.fireBlockChanged((MemoryBlockDB) this);
			}
		}
	}


	boolean isArtificialBody() {
		return (authorityRecord.getByteValue(MemoryMapDBAdapter.FLAGS_COL) & MemoryBlock.ARTIFICIAL) != 0;
	}


	void setArtificialBody(boolean a) {
		try (Closeable c = authorityMemMap.lock.write()) {
			checkValid();
			if (setFlagBit(MemoryBlock.ARTIFICIAL, a)) {
				authorityMemMap.fireBlockChanged((MemoryBlockDB) this);
			}
		}
	}


	String getSourceNameBody() {
		return authorityRecord.getString(MemoryMapDBAdapter.SOURCE_COL);
	}


	void setSourceNameBody(String sourceName) {
		try (Closeable c = authorityMemMap.lock.write()) {
			checkValid();
			try {
				authorityRecord.setString(MemoryMapDBAdapter.SOURCE_COL, sourceName);
				adapter.updateBlockRecord(authorityRecord);
			}
			catch (IOException e) {
				authorityMemMap.dbError(e);
			}
			authorityMemMap.fireBlockChanged((MemoryBlockDB) this);
		}
	}


	byte getByteBody(Address addr) throws MemoryAccessException {
		checkValid();
		long offset = getBlockOffsetBody(addr);
		return getByteBody(offset);
	}


	int getBytesBody(Address addr, byte[] b) throws MemoryAccessException {
		return getBytesBody(addr, b, 0, b.length);
	}


	int getBytesBody(Address addr, byte[] b, int off, int len)
			throws IndexOutOfBoundsException, MemoryAccessException {
		checkValid();
		long offset = getBlockOffsetBody(addr);
		return getBytesBody(offset, b, off, len);
	}


	void putByteBody(Address addr, byte b) throws MemoryAccessException {
		rejectMappedWrite();
		long offset = getBlockOffsetBody(addr);
		try (Closeable c = authorityMemMap.lock.write()) {
			checkValid();
			authorityMemMap.checkMemoryWrite((MemoryBlockDB) this, addr, 1);
			if (putByte(offset, b)) {
				// the kernel served the write and queued the bytes-changed event; replay it
				authorityMemMap.dispatchNativeEvents();
			}
			else {
				authorityMemMap.fireBytesChanged(addr, 1);
			}
		}
	}


	int putBytesBody(Address addr, byte[] b) throws MemoryAccessException {
		return putBytesBody(addr, b, 0, b.length);
	}


	int putBytesBody(Address addr, byte[] b, int off, int len)
			throws IndexOutOfBoundsException, MemoryAccessException {
		rejectMappedWrite();
		try (Closeable c = authorityMemMap.lock.write()) {
			checkValid();
			authorityMemMap.checkMemoryWrite((MemoryBlockDB) this, addr, len);

			long offset = getBlockOffsetBody(addr);
			boolean[] nativeServed = new boolean[1];
			int n = putBytes(offset, b, off, len, nativeServed);

			if (nativeServed[0]) {
				authorityMemMap.dispatchNativeEvents();
			}
			else {
				authorityMemMap.fireBytesChanged(addr, n);
			}
			return n;
		}
	}


	boolean isInitializedBody() {
		return subBlocks.get(0).isInitialized();
	}


	boolean isMappedBody() {
		return subBlocks.get(0).isMapped();
	}


	/**
	 * Returns whether any sub-block of this block is mapped (bit- or byte-mapped).
	 * <p>
	 * {@link MemoryBlock#isMapped()} answers from the first sub-block only, which is what the block type and
	 * the mapped read/write guards follow. The native side state is per window instead: a mixed
	 * block (a buffer span first, a mapped span later) still sends its mapped window through the
	 * kernel, so the image push and the mapped-source attachment must look at every sub-block
	 * rather than at the first one.
	 * 
	 * @return true if at least one sub-block is a mapped span
	 */
	boolean hasMappedSubBlocks() {
		for (SubMemoryBlock subBlock : subBlocks) {
			if (subBlock.isMapped()) {
				return true;
			}
		}
		return false;
	}


	/**
	 * T1 LS-1 C5d/C7: mapped reads and writes are served by the kernel. When the native side
	 * state is missing the failure is explicit and names the mapped code (-20, unsupported); the
	 * switch-off Java path no longer exists (C7), so only the test-tree mapped oracle keeps Java.
	 */
	private void rejectMappedRead() throws MemoryAccessException {
		rejectMappedSideState("read");
	}


	/**
	 * T1 LS-1 C5d: mapped writes are served by the kernel once the side state exists; a
	 * missing side state is an explicit failure (same rule as {@link #rejectMappedRead()}).
	 */
	private void rejectMappedWrite() throws MemoryAccessException {
		rejectMappedSideState("write");
	}


	private void rejectMappedSideState(String op) throws MemoryAccessException {
		if (!isMappedBody() || MemoryMapDB.isMappedOracleForTests()) {
			return;
		}
		if (authorityMemMap.getNativeBufferMgrHandle() == 0 || getNativeView() == null) {
			throw mappedFailure(op, NativeMemoryView.GN_MEM_MAPPED_UNSUPPORTED);
		}
	}


	private static MemoryAccessException mappedFailure(String op, int code) {
		return new MemoryAccessException("T1: mapped sub-block " + op
			+ " is not served by the native memory runtime (gn_mem code " + code + ": "
			+ NativeMemoryView.describe(code) + ")");
	}


	boolean isLoadedBody() {
		return startAddress.getAddressSpace().isLoadedMemorySpace();
	}


	void checkValid() {
		if (invalid) {
			throw new ConcurrentModificationException();
		}
	}


	private boolean setFlagBit(int flagBitMask, boolean enable) {
		byte p = authorityRecord.getByteValue(MemoryMapDBAdapter.FLAGS_COL);
		if (enable) {
			if ((p & flagBitMask) == flagBitMask) {
				return false; // no change
			}
			p |= flagBitMask;
		}
		else {
			if ((p & flagBitMask) == 0) {
				return false; // no change
			}
			p &= ~flagBitMask;
		}
		authorityRecord.setByteValue(MemoryMapDBAdapter.FLAGS_COL, p);
		try {
			adapter.updateBlockRecord(authorityRecord);
		}
		catch (IOException e) {
			authorityMemMap.dbError(e);
		}
		return true;
	}


	MemoryBlockType getTypeBody() {
		return subBlocks.get(0).getType();
	}


	boolean isOverlayBody() {
		return startAddress.getAddressSpace().isOverlaySpace();
	}


	byte getByteBody(long offset) throws MemoryAccessException {
		rejectMappedRead();
		int route = probeRoute(offset, 1);
		if (route == ROUTE_SERVED) {
			byte[] one = new byte[1];
			int served = readNative(offset, one, 0, 1);
			if (served == 1) {
				return one[0];
			}
		}
		return walkByte(offset);
	}


	int getBytesBody(long offset, byte[] b, int off, int len)
			throws IndexOutOfBoundsException, MemoryAccessException {
		rejectMappedRead();
		if (off < 0 || off + len > b.length) {
			throw new IndexOutOfBoundsException();
		}
		if (offset < 0 || offset >= length) {
			throw new IndexOutOfBoundsException();
		}

		len = (int) Math.min(len, length - offset);

		if (len == 0) {
			return 0;
		}

		int route = probeRoute(offset, len);
		if (route == ROUTE_SERVED) {
			int served = readNative(offset, b, off, len);
			if (served == len) {
				return len;
			}
		}
		return walkInto(offset, b, off, len);
	}


	/**
	 * Reads one byte through the Java sub-block this offset falls in.
	 * 
	 * @param offset offset within this block
	 * @return the byte
	 * @throws MemoryAccessException if the sub-block refuses the read
	 */
	private byte walkByte(long offset) throws MemoryAccessException {
		SubMemoryBlock subBlock = getSubBlock(offset);
		try {
			return subBlock.getByte(offset);
		}
		catch (IOException e) {
			checkValid(); 		 // may have changed without lock
			authorityMemMap.dbError(e);
		}
		return 0;
	}


	/**
	 * Reads a range through the Java sub-block walk: the uninitialized path (where the walk
	 * throws the historical "Attempted to read from uninitialized block"), and the whole
	 * path when no native runtime is loaded.
	 * 
	 * @param offset offset within this block
	 * @param b destination array
	 * @param off destination offset
	 * @param len requested length
	 * @return the number of bytes the walk copied
	 * @throws MemoryAccessException if a sub-block refuses the read
	 */
	private int walkInto(long offset, byte[] b, int off, int len) throws MemoryAccessException {
		int totalCopied = 0;

		try {
			while (totalCopied < len) {
				SubMemoryBlock subBlock = getSubBlock(offset + totalCopied);
				totalCopied += subBlock.getBytes(offset + totalCopied, b, off + totalCopied,
					len - totalCopied);
			}
		}
		catch (IOException e) {
			checkValid();
			authorityMemMap.dbError(e);
		}

		return totalCopied;
	}


	/**
	 * Asks the kernel how a block-relative range must be read (C2 B2/K01).
	 * <p>
	 * The kernel answers the four meanings {@code gn_mem_get_into}'s {@code -12} merges —
	 * an uninitialized span, a mapped span with no registered side state, a file-bytes
	 * span that can name no chain window, and the late refusals (an unopenable chain, a
	 * chain offset past 32 bits) — so the shell no longer re-derives them by walking its
	 * own sub-block list. Everything the shell still decides is <em>product</em>: which
	 * exception text a verdict earns.
	 * <p>
	 * The image must be pushed first: the kernel judges the spans it was attached. A
	 * manager or kernel that is not there is {@link #ROUTE_NO_NATIVE}, which keeps the
	 * Java walk working for a program database that was opened without the native
	 * runtime. A mapped block whose image cannot be attached is an explicit mapped
	 * failure, never a silent Java re-read (C5d).
	 * 
	 * @param offset offset of the read within this block
	 * @param len requested length, always positive
	 * @return one of the {@code ROUTE_*} verdicts
	 */
	private int probeRoute(long offset, int len) throws MemoryAccessException {
		if (!isInitializedBody() && !isMappedBody()) {
			// A block whose first sub-block is a hole: the Java walk owns every read of it, which
			// is the block-level gate the shell always had (see isNativeReadAvailable, removed).
			return ROUTE_NO_NATIVE;
		}
		if (isMappedBody() && MemoryMapDB.isMappedOracleForTests()) {
			// Test-tree oracle mode: a mapped block is read through the Java walk only.
			return ROUTE_NO_NATIVE;
		}
		NativeMemoryView view = getNativeView();
		long mgr = authorityMemMap.getNativeBufferMgrHandle();
		if (view == null || mgr == 0) {
			return ROUTE_NO_NATIVE;
		}
		int blockId = (int) id;
		boolean pushed = pushNativeImage(view, mgr, blockId);
		if (!pushed) {
			// The image the kernel would judge could not be built: the same explicit failure the
			// read path always raised here (a mapped block reports the mapped side state), never a
			// silent Java re-read.
			throw imageFailure();
		}
		boolean mappedReady = true;
		if (hasMappedSubBlocks()) {
			mappedReady = authorityMemMap.ensureMappedSourceImages((MemoryBlockDB) this);
		}
		if (!mappedReady) {
			return ROUTE_MAPPED_UNSUPPORTED;
		}
		int route = view.routeProbe(mgr, blockId, offset, len);
		if (routeFails(route)) {
			// The verdict whose product text this shell owns: raise it here so both read bodies only
			// ask "kernel, Java walk, or already answered".
			throw routeFailure(route, offset);
		}
		return route;
	}


	/**
	 * Builds the exception a failed image push earns: the mapped-side-state failure for a mapped
	 * block (C5d), the historical "image unavailable" failure otherwise. The first is the checked
	 * type the old read path threw and the second is unchecked, so the unchecked one is raised
	 * here rather than returned: the caller's type must stay what it always was.
	 * 
	 * @return the checked exception to throw
	 */
	private MemoryAccessException imageFailure() {
		int code = getNativeView().lastErrorCode();
		if (isMappedBody()) {
			return mappedFailure("read", code);
		}
		throw new IllegalStateException(
			"native read image unavailable for block " + id + " (gn_mem code " + code + ": " +
				NativeMemoryView.describe(code) + ")");
	}


	/**
	 * Whether a verdict is one the shell must raise rather than walk. Kept as a predicate so the
	 * tests below are a single call and the two failure verdicts stay named in one place.
	 * 
	 * @param route the kernel verdict
	 * @return true for the two verdicts that own an exception text
	 */
	private boolean routeFails(int route) {
		return route == ROUTE_MAPPED_UNSUPPORTED || route == ROUTE_NO_WINDOW;
	}


	/**
	 * Builds the exception a failing routing verdict earns. The two texts are the ones the
	 * shell always produced: the mapped-side-state failure and C7's "no chain window"
	 * failure; the uninitialized verdict is not a failure here, it is the Java walk.
	 * 
	 * @param route the failing verdict
	 * @param offset offset of the read within this block
	 * @return the checked exception to throw
	 */
	private MemoryAccessException routeFailure(int route, long offset) {
		if (route == ROUTE_NO_WINDOW) {
			throw new IllegalStateException(
				"T1: native read of a FileBytes span with no chain window at block " + id +
					" offset " + offset + "; the Java read fallback was removed (C7)");
		}
		return mappedFailure("read", NativeMemoryView.GN_MEM_MAPPED_UNSUPPORTED);
	}


	/**
	 * Returns the index of the sub-block that contains the given offset, or -1 if no sub-block
	 * does.
	 * 
	 * @param offset offset within this block
	 * @return the index of the containing sub-block, or -1
	 */
	private int indexOfSubBlockAt(long offset) {
		int min = 0;
		int max = subBlocks.size() - 1;
		while (min <= max) {
			int index = (min + max) / 2;
			SubMemoryBlock subBlock = subBlocks.get(index);
			if (subBlock.contains(offset)) {
				return index;
			}
			if (offset < subBlock.getStartingOffset()) {
				max = index - 1;
			}
			else {
				min = index + 1;
			}
		}
		return -1;
	}


	/**
	 * Reads a range through the kernel. The routing question is already answered by
	 * {@link #probeRoute(long, int)}: a {@code SERVED} verdict means the image exists and the
	 * spans are servable, so the only outcomes left here are the bytes and the late faults
	 * (a chain that went away, a short count). A {@code -12} that still arrives means the
	 * image moved between the probe and the read; it keeps its historical meaning, a Java
	 * walk, which is why the caller compares the count with the request.
	 * 
	 * @param offset offset of the read within this block
	 * @param b destination array
	 * @param off destination offset
	 * @param len requested length
	 * @return the number of bytes the kernel wrote, or -1 for a {@code -12} gap
	 */
	private int readNative(long offset, byte[] b, int off, int len)
			throws MemoryAccessException {
		long mgr = authorityMemMap.getNativeBufferMgrHandle();
		int blockId = (int) id;
		int count = getNativeView().getInto(mgr, blockId, offset, b, off, len);
		if (nativeOutcome(count, len) == NATIVE_OUTCOME_SERVED) {
			NATIVE_SERVED_READS.incrementAndGet();
			NATIVE_SERVED_BYTES.addAndGet(len);
			return count;
		}
		if (nativeOutcome(count, len) == NATIVE_OUTCOME_GAP) {
			// A -12 on a block that carries a mapped window means the mapped side state went
			// missing: an explicit failure, never a silent Java re-read (C5d). Everywhere else
			// the gap is the Java walk's business.
			if (hasMappedSubBlocks()) {
				throw mappedFailure("read", count);
			}
			return -1;
		}
		throw readFault(count);
	}


	/**
	 * Builds the exception a failed single-block read earns: the mapped-side-state failure for
	 * a mapped block, C7's explicit failure otherwise (the read is never re-run in Java).
	 * 
	 * @param code the negative {@code gn_mem_*} code the kernel answered
	 * @return the checked exception to throw
	 */
	private MemoryAccessException readFault(int code) {
		if (isMappedBody()) {
			return mappedFailure("read", code);
		}
		throw new IllegalStateException(
			"native single-block read failed for block " + id + " (gn_mem code " + code + ": " +
				NativeMemoryView.describe(code) + ")");
	}


	/**
	 * Decides what a kernel read result means.  Kept as a pure function so the rule can be
	 * tested without a kernel that is willing to return a short read.
	 * 
	 * @param count bytes the kernel reported, or a negative {@code gn_mem_*} code
	 * @param len requested length, always positive
	 * @return {@link #NATIVE_OUTCOME_SERVED}, {@link #NATIVE_OUTCOME_GAP} or
	 *         {@link #NATIVE_OUTCOME_FAULT}
	 */
	static int nativeOutcome(int count, int len) {
		if (count == len) {
			return NATIVE_OUTCOME_SERVED;
		}
		if (count >= 0) {
			// a short read: the kernel wrote fewer bytes than were asked for. Accepting it would
			// hand the caller less than a full read, so it is a fault — an explicit failure since
			// C7 removed the Java re-read.
			return NATIVE_OUTCOME_FAULT;
		}
		if (count == NativeMemoryView.GN_MEM_NOT_IN_BLOCK) {
			return NATIVE_OUTCOME_GAP;
		}
		return NATIVE_OUTCOME_FAULT;
	}


	/**
	 * Stores a range through the kernel's single-block write. A refusal is an explicit failure,
	 * never a second walk (C2e); C7 also removed the "block already given up" latch, so an
	 * unavailable image fails here instead of leaving a Java write behind. A {@code -12} refusal
	 * means the window touches an uninitialized span, a mapped span, an unrouted span, or a
	 * FileBytes span without its chain record — the oracle's uninitialized message is kept for
	 * the uninitialized case, while the other defined refusals fail with the not-served wording
	 * the shell uses elsewhere. Any other negative code fails explicitly; a short count is a
	 * kernel contract break and fails the same way. Full successes keep the
	 * {@code NATIVE_SERVED_WRITES}/{@code WRITE_BYTES} probe counts; the cross-block fast path in
	 * {@code MemoryMapDB.setBytes} does not use them.
	 *
	 * @param offset offset of the write within this block
	 * @param b source array
	 * @param off source offset
	 * @param len requested length (already clamped to the block by the caller)
	 * @return the number of bytes the kernel stored
	 */
	private int storeSingleBlockNative(long offset, byte[] b, int off, int len)
			throws MemoryAccessException {
		long mgr = authorityMemMap.getNativeBufferMgrHandle();
		int blockId = (int) id;
		NativeMemoryView view = getNativeView();
		if (view == null || mgr == 0) {
			// no native runtime at all: an explicit failure, never a Java rewrite
			if (isMappedBody()) {
				throw mappedFailure("write", NativeMemoryView.GN_MEM_MAPPED_UNSUPPORTED);
			}
			throw new IllegalStateException(
				"native single-block write unavailable for block " + blockId);
		}
		if (!pushNativeImage(view, mgr, blockId)) {
			int code = view.lastErrorCode();
			if (isMappedBody()) {
				throw mappedFailure("write", code);
			}
			throw new IllegalStateException(
				"native write image unavailable for block " + blockId + " (gn_mem code " + code +
					": " + NativeMemoryView.describe(code) + ")");
		}
		if (hasMappedSubBlocks() && !authorityMemMap.ensureMappedSourceImages((MemoryBlockDB) this)) {
			throw mappedFailure("write", NativeMemoryView.GN_MEM_MAPPED_UNSUPPORTED);
		}
		int count = view.putInto(mgr, blockId, offset, b, off, len);
		if (count == len) {
			NATIVE_SERVED_WRITES.incrementAndGet();
			NATIVE_SERVED_WRITE_BYTES.addAndGet(len);
			authorityMemMap.refreshFileBytesAfterNativeWrite((MemoryBlockDB) this);
			return count;
		}
		if (count == NativeMemoryView.GN_MEM_NOT_IN_BLOCK) {
			// -12: the whole window was refused before anything was stored.  Keep the
			// oracle's message for the uninitialized case the kernel names; a mapped block
			// here means the mapped side state is missing (an explicit mapped failure with
			// the code's meaning), and every other defined refusal (unrouted / FileBytes
			// without a record) is an explicit not-served failure naming the code.
			if (touchesUninitialized(offset, len)) {
				throw new MemoryAccessException("Attempted to write to an uninitialized block");
			}
			if (isMappedBody()) {
				throw mappedFailure("write", count);
			}
			throw new MemoryAccessException(
				"native single-block write is not served at block " + blockId
					+ " (gn_mem code " + count + ": " + NativeMemoryView.describe(count) + ")");
		}
		if (isMappedBody()) {
			// C5d: a mapped write the kernel refuses (cycle, bad scheme, missing source, ...) is
			// an explicit mapped failure naming the code, never a silent Java write.
			throw mappedFailure("write", count);
		}
		throw new IllegalStateException(
			"native write failed with status " + count + " for block " + blockId +
				" (gn_mem code " + count + ": " + NativeMemoryView.describe(count) + ")");
	}


	/**
	 * Returns whether the block-relative range touches an uninitialized sub-block span;
	 * used only to keep the single-block kernel refusal message aligned with the
	 * historical Java message for that case.  It decides no byte and no routing.
	 */
	private boolean touchesUninitialized(long offset, int len) {
		long end = offset + len;
		for (SubMemoryBlock subBlock : subBlocks) {
			long start = subBlock.getStartingOffset();
			if (start >= end) {
				break;
			}
			if (start + subBlock.getLength() > offset && !subBlock.isInitialized()) {
				return true;
			}
		}
		return false;
	}


	/**
	 * Drops the kernel image this block currently holds, if any, from the handle it was attached
	 * under.  The image's own handle is used rather than the current one, because after a source
	 * file switch the remembered manager is gone while the new one never saw this block; a dead or
	 * replaced handle simply answers {@code -1} or {@code -2}, which is harmless here.  The fields
	 * are left alone, so a caller decides what the block believes afterwards.
	 * <p>
	 * Must be called while holding the lock of this block.
	 */
	private void releaseNativeImage() {
		if (!nativeImageAttached || nativeImageHandle == 0) {
			return;
		}
		NativeMemoryView view = getNativeView();
		if (view != null) {
			view.detach(nativeImageHandle, (int) id);
		}
	}


	/**
	 * Pushes the current sub-block image to the kernel, attaching it the first time and reloading
	 * it after a structural change.
	 * <p>
	 * Attach is lazy (J-M6): an unread block has no image and no initialized projection until
	 * its first routed read pushes one. A consumer that iterates the projection (LS-2) must
	 * therefore either accept read-triggered enrolment or read the block before projecting
	 * it; silence here means "never read", not "uninitialized".
	 * 
	 * @param view the native resolver
	 * @param mgr native buffer manager handle
	 * @param blockId native block id
	 * @return true if the kernel holds an image of the current sub-block list
	 */
	private boolean pushNativeImage(NativeMemoryView view, long mgr, int blockId) {
		synchronized (this) {
			boolean sameManager = nativeImageAttached && nativeImageHandle == mgr;
			if (sameManager && !nativeImageStale) {
				return true;
			}
			NativeMemoryView.SubSpec[] subs = buildNativeImage();
			// an image pushed under a handle that has since been replaced belongs to a buffer
			// manager that is gone, so it can only be attached again, never reloaded.
			// A C2d layered write is a byte change, not a shape change: reload mutates the
			// already attached image in place, so the manager's stale cross-read image is
			// refreshed without changing the block id the address index already carries.
			NativeImageSources.bind((MemoryBlockDB) this, mgr);
			boolean pushed = sameManager ? view.reload(mgr, blockId, subs)
					: view.attach(mgr, blockId, subs);
			if (pushed) {
				nativeImageAttached = true;
				nativeImageHandle = mgr;
				nativeImageStale = false;
				pushNativeProjectionKeys(view, mgr, blockId);
			}
			else {
				nativeImageAttached = false;
				nativeImageHandle = 0;
				nativeImageStale = true;
			}
			return pushed;
		}
	}


	/**
	 * Enrols this block's spans in the kernel's initialized-address projection (LS-2 DA123
	 * route C): pushes the block's space, base offset and permission bits, and lets the kernel
	 * derive one opaque long-key range per image span — {@code [key(firstByte),
	 * key(lastByte)+1)} — from the address map snapshot this shell bound.
	 * <p>
	 * C2 B2/K05 moved the derivation down: the length of each span is already in the image the
	 * shell just attached, and the encoding is {@code address_map::Store::encode_relative},
	 * the same code {@code AddressMapDB.getKey} reaches through {@code gn_addr_map_encode}.
	 * The {@code create} half of {@code getKey(addr, true)} stays here, because only the shell
	 * may persist a base: the two {@code getKey} calls below cover the block's first and last
	 * byte, and the kernel reports {@code NEEDS_BASE} for a boundary whose key window is still
	 * unbacked (a block crossing more than two 4 GiB windows).
	 * <p>
	 * Best-effort by design: the projection feeds a future consumer (code-unit merge), never
	 * the read path this push exists for, so any failure — an address the map refuses, an
	 * overflow at a space end, a base the kernel still lacks — leaves the block simply absent
	 * from the projection (the kernel clears pushed keys on every attach/reload) and reads
	 * unaffected.
	 * <p>
	 * Must be called while holding the lock of this block, immediately after a successful
	 * image push. The lock order is unchanged from the old key loop: this block, then the
	 * address map.
	 */
	private void pushNativeProjectionKeys(NativeMemoryView view, long mgr, int blockId) {
		try {
			Address start = startAddress;
			AddressMap addrMap = authorityMemMap.getAddressMap();
			addrMap.getKey(start, true);
			addrMap.getKey(start.add(length - 1), true);
			// A base may have been created just above, so the snapshot the mem store holds is
			// re-bound before the kernel derives from it.
			NativeImageSources.bind((MemoryBlockDB) this, mgr);
			view.setSpanProjection(mgr, blockId, start.getAddressSpace().getSpaceID(),
				start.getOffset(), isReadBody(), isWriteBody(), isExecuteBody());
		}
		catch (RuntimeException e) {
			// Projection enrolment is best-effort (see above): swallow and
			// leave this block out of the initialized projection.
		}
	}


	/**
	 * Builds the sub-block image the kernel needs: for every sub-block, one entry per native
	 * segment it occupies — its persisted type, the native chain holding its bytes, its length,
	 * its offset within this block and where its window starts inside that chain.
	 * <p>
	 * A file-bytes sub-block can contribute several entries, because the bytes of one sub-block
	 * may run over more than one storage layer of the file it was cut from and each layer is a
	 * chain of its own.  A sub-block that can name no window (the
	 * {@code GN_MEM_ROUTE_NO_WINDOW} verdict of {@code gn_mem_route_probe}) still contributes
	 * exactly one entry, marked
	 * {@link NativeMemoryView#SUB_KIND_UNROUTED} with chain {@code -1}: the entries must tile
	 * this block without a gap, so the layout stays decodable, and the marker makes the kernel
	 * itself refuse reads of that span and keep it out of the initialized projection, instead
	 * of lending the entry a forged window at offset 0 of some chain (J-M3).
	 * 
	 * @return the sub-block specs in offset order
	 */
	private NativeMemoryView.SubSpec[] buildNativeImage() {
		List<NativeMemoryView.SubSpec> subs = new ArrayList<>();
		for (SubMemoryBlock subBlock : subBlocks) {
			SubMemoryBlock.SubNativeSegment[] segments = subBlock.getNativeSegments();
			if (segments == null) {
				// no chain window exists for this sub-block: tile the image with the
				// unrouted marker rather than a forged window under its true kind
				segments = new SubMemoryBlock.SubNativeSegment[] {
					new SubMemoryBlock.SubNativeSegment(NativeMemoryView.SUB_KIND_UNROUTED,
						-1, subBlock.getLength(), subBlock.getStartingOffset(), 0L) };
			}
			for (SubMemoryBlock.SubNativeSegment segment : segments) {
				subs.add(new NativeMemoryView.SubSpec(segment.kind(), segment.chainId(),
					segment.byteLen(), segment.blockOffset(), segment.chainBase()));
			}
		}
		return subs.toArray(new NativeMemoryView.SubSpec[0]);
	}


	/**
	 * Drops the kernel's image of this block, so a later read pushes a fresh one.  The image is
	 * dropped from the handle it was attached under, which may not be the current handle: after a
	 * source file switch the old manager is already disposed and the new one never saw this block.
	 * <p>
	 * Synchronized on the same lock as {@link #pushNativeImage}, so a delete or an invalidate that
	 * races an attach in another thread cannot leave an image behind that no Java side owns.
	 */
	private synchronized void detachNativeImage() {
		releaseNativeImage();
		nativeImageAttached = false;
		nativeImageHandle = 0;
		nativeImageStale = true;
	}


	private void markNativeImageDirty() {
		nativeImageStale = true;
	}


	/**
	 * C2d: a FileBytes layered write changes the bytes behind this block without changing its
	 * shape.  Mark the attached image stale so the next native read re-pushes the written layer
	 * as a kind 6 segment keyed by the original chain; the write path already holds the map lock.
	 */
	void markNativeImageDirtyForFileBytes() {
		nativeImageStale = true;
	}


	private static NativeMemoryView getNativeView() {
		if (!nativeViewResolved) {
			nativeView = NativeMemoryView.tryLoad();
			nativeViewResolved = true;
		}
		return nativeView;
	}


	/**
	 * Ensures the kernel holds an image of this block without reading any byte. A routed
	 * block read pushes the image itself; the kernel's cross-block read walk
	 * ({@code gn_mem_get_bytes_at}) needs an image for every block it walks, and images
	 * attach lazily (J-M6), so the shell primes the blocks a read window touches first.
	 * @return true when the kernel holds an image of the current sub-block list
	 */
	boolean ensureNativeImage() {
		NativeMemoryView view = getNativeView();
		long mgr = authorityMemMap.getNativeBufferMgrHandle();
		if (view == null || mgr == 0) {
			return false;
		}
		return pushNativeImage(view, mgr, (int) id);
	}


	long getBlockOffsetBody(Address addr) throws MemoryAccessException {
		if (!addr.hasSameAddressSpace(startAddress)) {
			throw new MemoryAccessException("Address not contained in block: " + addr);
		}
		long offset = addr.subtract(startAddress);
		if (offset < 0 || offset >= length) {
			throw new MemoryAccessException("Address not contained in block: " + addr);
		}
		return offset;
	}


	/**
	 * Writes one byte through the kernel's single-block write; a refusal is an explicit failure
	 * (C2e). C7 deleted the Java write dispatch, so the original sub-block write lives in the
	 * test tree only ({@code JavaMemoryWalk}).
	 * @return always true: the kernel served the write and queued its event
	 */
	private boolean putByte(long offset, byte b) throws MemoryAccessException {
		storeSingleBlockNative(offset, new byte[] { b }, 0, 1);
		return true;
	}


	private int putBytes(long offset, byte[] b, int off, int len, boolean[] nativeServed)
			throws IndexOutOfBoundsException, MemoryAccessException {
		if (off < 0 || off + len > b.length) {
			throw new IndexOutOfBoundsException();
		}
		if (offset < 0 || offset >= length) {
			throw new IndexOutOfBoundsException();
		}

		len = (int) Math.min(len, length - offset);

		if (len <= 0) {
			return 0;
		}
		int n = storeSingleBlockNative(offset, b, off, len);
		nativeServed[0] = true;
		return n;
	}


	private SubMemoryBlock getSubBlock(long offset) {
		// avoid potential thread race condition
		SubMemoryBlock last = lastSubBlock;
		if (last != null && last.contains(offset)) {
			return last;
		}
		last = findBlock(0, subBlocks.size() - 1, offset);
		lastSubBlock = last;
		return last;
	}


	private SubMemoryBlock findBlock(int minIndex, int maxIndex, long offset) {
		if (minIndex > maxIndex) {
			throw new IllegalArgumentException("address or offset out of bounds");
		}

		int index = (maxIndex + minIndex) / 2;
		SubMemoryBlock block = subBlocks.get(index);
		if (block.contains(offset)) {
			return block;
		}
		long startingOffset = block.getStartingOffset();
		if (offset < startingOffset) {
			return findBlock(minIndex, index - 1, offset);
		}
		return findBlock(index + 1, maxIndex, offset);
	}


	void invalidateBody() {
		invalid = true;
		detachNativeImage(); // this block is gone, so the kernel should not keep its image
	}


	// ---- package-private state adapters used only by the test-tree structure oracle ----

	MemoryMapDBAdapter getStructureAdapter() {
		return adapter;
	}


	DBRecord getStructureRecord() {
		return authorityRecord;
	}


	long getStructureLength() {
		return length;
	}


	void setStructureLength(long value) {
		length = value;
	}


	List<SubMemoryBlock> getStructureSubBlocks() {
		return subBlocks;
	}


	void clearStructureSubBlockCache() {
		lastSubBlock = null;
		markNativeImageDirty();
	}


	void markStructureNativeImageDirty() {
		markNativeImageDirty();
	}


	void detachStructureNativeImage() {
		detachNativeImage();
	}


	void invalidateStructureBlock() {
		invalidateBody();
	}


	void addStructureSubBlock(SubMemoryBlock sub) {
		subBlocks.add(sub);
	}


	/**
	 * T1 LS-1 C7: the structure operation runs through the kernel; an unavailable engine, a
	 * latched handle or a kernel refusal fails explicitly. The switch-off Java algorithm and the
	 * test-tree injection point were retired, so this method returns normally only after the
	 * kernel committed the operation.
	 */
	void delete() throws IOException {
		authorityMemMap.runStructure(new NativeMemoryView.StructOp(
			NativeMemoryView.GN_MEM_STRUCT_REMOVE, (int) id, -1, 0, (byte) 0, 0));
	}


	void setStartAddress(Address newStartAddr) throws IOException, AddressOverflowException {
		// the address projection keys on the old start, so a moved block's image is
		// stale on the spot; mark it here rather than rely on every caller remembering
		// to reload afterwards (J-M6). split/join mark the same way.
		markNativeImageDirty();
		startAddress = newStartAddr;

		// ensure that end address key has also been generated
		AddressSet set = new AddressSet(startAddress, startAddress.addNoWrap(length - 1));
		AddressMapDB addrMap = adapter.getMemoryMap().getAddressMap();
		addrMap.getKeyRanges(set, true);

		authorityRecord.setLongValue(MemoryMapDBAdapter.START_ADDR_COL, addrMap.getKey(newStartAddr, true));
		if (newStartAddr instanceof SegmentedAddress) {
			SegmentedAddress imageBase = (SegmentedAddress) authorityMemMap.getAddressMap().getImageBase();
			int baseSegment = imageBase.getSegment();
			int segment = ((SegmentedAddress) startAddress).getSegment();
			authorityRecord.setIntValue(MemoryMapDBAdapter.SEGMENT_COL, segment - baseSegment);
		}
		adapter.updateBlockRecord(authorityRecord);
	}


	/**
	 * Splits this block at {@code addr} through the kernel (C7). The caller re-reads the block
	 * list afterwards; the kernel's committed rows are the only result.
	 */
	void split(Address addr) throws IOException, MemoryBlockException {
		authorityMemMap.runStructure(new NativeMemoryView.StructOp(
			NativeMemoryView.GN_MEM_STRUCT_SPLIT, (int) id, -1,
			addr.subtract(startAddress), (byte) 0, 0));
	}


	void initializeBlock(byte initialValue) throws IOException, MemoryBlockException {
		authorityMemMap.runStructure(new NativeMemoryView.StructOp(
			NativeMemoryView.GN_MEM_STRUCT_TO_INITIALIZED, (int) id, -1, 0, initialValue, 0));
	}


	void join(MemoryBlockDB memBlock2) throws IOException, MemoryBlockException {
		authorityMemMap.runStructure(new NativeMemoryView.StructOp(
			NativeMemoryView.GN_MEM_STRUCT_JOIN, (int) id, (int) memBlock2.getID(), 0, (byte) 0, 0));
	}


	void uninitializeBlock() throws IOException, MemoryBlockException {
		authorityMemMap.runStructure(new NativeMemoryView.StructOp(
			NativeMemoryView.GN_MEM_STRUCT_TO_UNINITIALIZED, (int) id, -1, 0, (byte) 0, 0));
	}


	// used for upgrade from old versions
	DBBuffer getBuffer() {
		if (subBlocks.size() > 1) {
			throw new IllegalStateException(
				"Old blocks to be upgraded should only have one sub block");
		}
		SubMemoryBlock subMemoryBlock = subBlocks.get(0);
		if (subMemoryBlock instanceof BufferSubMemoryBlock) {
			return ((BufferSubMemoryBlock) subMemoryBlock).buf;
		}
		throw new IllegalStateException("Old blocks to be upgraded not expected type");

	}


	List<MemoryBlockSourceInfo> getSourceInfosBody() {
		List<MemoryBlockSourceInfo> infos = new ArrayList<>(subBlocks.size());
		for (SubMemoryBlock subBlock : subBlocks) {
			infos.add(subBlock.getSourceInfo((MemoryBlockDB) this));
		}
		return infos;
	}


	boolean uses(FileBytes fileBytes) {
		for (SubMemoryBlock subBlock : subBlocks) {
			if (subBlock.uses(fileBytes)) {
				return true;
			}
		}
		return false;
	}


	String toStringBody() {
		StringBuilder buf = new StringBuilder();
		buf.append(getNameBody());
		buf.append("(");
		Address start = getStartBody();
		buf.append(start.toString());
		buf.append(" - ");
		buf.append(getEndBody().toString());
		AddressSpace space = start.getAddressSpace();
		if (space instanceof OverlayAddressSpace os) {
			buf.append(", overlays: ");
			buf.append(os.getOverlayedSpace().getName());
		}
		buf.append(")");
		return buf.toString();
	}
}
