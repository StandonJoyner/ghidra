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

public class MemoryBlockDB implements MemoryBlock {

	private MemoryMapDBAdapter adapter;
	protected DBRecord record;
	private Address startAddress;
	private long length;
	private List<SubMemoryBlock> subBlocks;
	protected MemoryMapDB memMap;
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

	private List<MemoryBlockDB> mappedBlocks; // list of mapped blocks which map onto this block

	MemoryBlockDB(MemoryMapDBAdapter adapter, DBRecord record, List<SubMemoryBlock> subBlocks) {
		this.adapter = adapter;
		this.record = record;
		this.memMap = adapter.getMemoryMap();
		id = record.getKey();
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
		this.record = lRecord;
		AddressMap addrMap = memMap.getAddressMap();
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
		memMap.getMemoryAddressSetViews();
		return mappedBlocks;
	}

	@Override
	public int compareTo(MemoryBlock o) {
		return startAddress.compareTo(o.getStart());
	}

	@Override
	public int getFlags() {
		return record.getByteValue(MemoryMapDBAdapter.FLAGS_COL);
	}

	@Override
	public InputStream getData() {
		return new MemoryBlockInputStream(this);
	}

	@Override
	public boolean contains(Address addr) {
		if (addr.hasSameAddressSpace(startAddress)) {
			long offset = addr.subtract(startAddress);
			return offset >= 0 && offset < length;
		}
		return false;
	}

	@Override
	public Address getStart() {
		return startAddress;
	}

	@Override
	public Address getEnd() {
		return startAddress.add(length - 1);
	}

	@Override
	public long getSize() {
		return length;
	}

	@Override
	public BigInteger getSizeAsBigInteger() {
		return NumericUtilities.unsignedLongToBigInteger(length);
	}

	@Override
	public AddressRange getAddressRange() {
		try {
			return new AddressRangeImpl(startAddress, length);
		}
		catch (AddressOverflowException e) {
			throw new RuntimeException(e); // unexpected
		}
	}

	@Override
	public String getName() {
		String name = record.getString(MemoryMapDBAdapter.NAME_COL);
		if (name == null) {
			name = "";
		}
		return name;
	}

	@Override
	public void setName(String name) throws LockException {
		String oldName = getName();
		try (Closeable c = memMap.lock.write()) {
			checkValid();
			if (oldName.equals(name)) {
				return;
			}
			memMap.checkBlockName(name);
			try {
				record.setString(MemoryMapDBAdapter.NAME_COL, name);
				adapter.updateBlockRecord(record);
			}
			catch (IOException e) {
				memMap.dbError(e);
			}
			memMap.fireBlockChanged(this);
		}
	}

	@Override
	public String getComment() {
		return record.getString(MemoryMapDBAdapter.COMMENTS_COL);
	}

	@Override
	public void setComment(String comment) {
		try (Closeable c = memMap.lock.write()) {
			checkValid();
			try {
				record.setString(MemoryMapDBAdapter.COMMENTS_COL, comment);
				adapter.updateBlockRecord(record);
				memMap.fireBlockChanged(this);
			}
			catch (IOException e) {
				memMap.dbError(e);
			}
		}
	}

	@Override
	public boolean isRead() {
		return (record.getByteValue(MemoryMapDBAdapter.FLAGS_COL) & READ) != 0;
	}

	@Override
	public void setRead(boolean r) {
		try (Closeable c = memMap.lock.write()) {
			checkValid();
			if (setFlagBit(READ, r)) {
				memMap.fireBlockChanged(this);
			}
		}
	}

	@Override
	public boolean isWrite() {
		return (record.getByteValue(MemoryMapDBAdapter.FLAGS_COL) & WRITE) != 0;
	}

	@Override
	public void setWrite(boolean w) {
		try (Closeable c = memMap.lock.write()) {
			checkValid();
			if (setFlagBit(WRITE, w)) {
				memMap.fireBlockChanged(this);
			}
		}
	}

	@Override
	public boolean isExecute() {
		return (record.getByteValue(MemoryMapDBAdapter.FLAGS_COL) & EXECUTE) != 0;
	}

	@Override
	public void setExecute(boolean x) {
		try (Closeable c = memMap.lock.write()) {
			checkValid();
			if (setFlagBit(EXECUTE, x)) {
				memMap.blockExecuteChanged(this);
				memMap.fireBlockChanged(this);
			}
		}
	}

	@Override
	public void setPermissions(boolean read, boolean write, boolean execute) {
		try (Closeable c = memMap.lock.write()) {
			checkValid();
			boolean changed = setFlagBit(READ, read);
			changed |= setFlagBit(WRITE, write);
			changed |= setFlagBit(EXECUTE, execute);
			if (changed) {
				memMap.blockExecuteChanged(this);
				memMap.fireBlockChanged(this);
			}
		}
	}

	@Override
	public boolean isVolatile() {
		return (record.getByteValue(MemoryMapDBAdapter.FLAGS_COL) & VOLATILE) != 0;
	}

	@Override
	public void setVolatile(boolean v) {
		try (Closeable c = memMap.lock.write()) {
			checkValid();
			if (setFlagBit(VOLATILE, v)) {
				memMap.fireBlockChanged(this);
			}
		}
	}

	@Override
	public boolean isArtificial() {
		return (record.getByteValue(MemoryMapDBAdapter.FLAGS_COL) & ARTIFICIAL) != 0;
	}

	@Override
	public void setArtificial(boolean a) {
		try (Closeable c = memMap.lock.write()) {
			checkValid();
			if (setFlagBit(ARTIFICIAL, a)) {
				memMap.fireBlockChanged(this);
			}
		}
	}

	@Override
	public String getSourceName() {
		return record.getString(MemoryMapDBAdapter.SOURCE_COL);
	}

	@Override
	public void setSourceName(String sourceName) {
		try (Closeable c = memMap.lock.write()) {
			checkValid();
			try {
				record.setString(MemoryMapDBAdapter.SOURCE_COL, sourceName);
				adapter.updateBlockRecord(record);
			}
			catch (IOException e) {
				memMap.dbError(e);
			}
			memMap.fireBlockChanged(this);
		}
	}

	@Override
	public byte getByte(Address addr) throws MemoryAccessException {
		checkValid();
		long offset = getBlockOffset(addr);
		return getByte(offset);
	}

	@Override
	public int getBytes(Address addr, byte[] b) throws MemoryAccessException {
		return getBytes(addr, b, 0, b.length);
	}

	@Override
	public int getBytes(Address addr, byte[] b, int off, int len)
			throws IndexOutOfBoundsException, MemoryAccessException {
		checkValid();
		long offset = getBlockOffset(addr);
		return getBytes(offset, b, off, len);
	}

	@Override
	public void putByte(Address addr, byte b) throws MemoryAccessException {
		rejectMappedWrite();
		long offset = getBlockOffset(addr);
		try (Closeable c = memMap.lock.write()) {
			checkValid();
			memMap.checkMemoryWrite(this, addr, 1);
			if (putByte(offset, b)) {
				// the kernel served the write and queued the bytes-changed event; replay it
				memMap.dispatchNativeEvents();
			}
			else {
				memMap.fireBytesChanged(addr, 1);
			}
		}
	}

	@Override
	public int putBytes(Address addr, byte[] b) throws MemoryAccessException {
		return putBytes(addr, b, 0, b.length);
	}

	@Override
	public int putBytes(Address addr, byte[] b, int off, int len)
			throws IndexOutOfBoundsException, MemoryAccessException {
		rejectMappedWrite();
		try (Closeable c = memMap.lock.write()) {
			checkValid();
			memMap.checkMemoryWrite(this, addr, len);

			long offset = getBlockOffset(addr);
			boolean[] nativeServed = new boolean[1];
			int n = putBytes(offset, b, off, len, nativeServed);

			if (nativeServed[0]) {
				memMap.dispatchNativeEvents();
			}
			else {
				memMap.fireBytesChanged(addr, n);
			}
			return n;
		}
	}

	@Override
	public boolean isInitialized() {
		return subBlocks.get(0).isInitialized();
	}

	@Override
	public boolean isMapped() {
		return subBlocks.get(0).isMapped();
	}

	/**
	 * Returns whether any sub-block of this block is mapped (bit- or byte-mapped).
	 * <p>
	 * {@link #isMapped()} answers from the first sub-block only, which is what the block type and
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
		if (!isMapped() || MemoryMapDB.isMappedOracleForTests()) {
			return;
		}
		if (memMap.getNativeBufferMgrHandle() == 0 || getNativeView() == null) {
			throw mappedFailure(op, NativeMemoryView.GN_MEM_MAPPED_UNSUPPORTED);
		}
	}

	private static MemoryAccessException mappedFailure(String op, int code) {
		return new MemoryAccessException("T1: mapped sub-block " + op
			+ " is not served by the native memory runtime (gn_mem code " + code + ": "
			+ NativeMemoryView.describe(code) + ")");
	}

	@Override
	public boolean isLoaded() {
		return startAddress.getAddressSpace().isLoadedMemorySpace();
	}

	void checkValid() {
		if (invalid) {
			throw new ConcurrentModificationException();
		}
	}

	private boolean setFlagBit(int flagBitMask, boolean enable) {
		byte p = record.getByteValue(MemoryMapDBAdapter.FLAGS_COL);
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
		record.setByteValue(MemoryMapDBAdapter.FLAGS_COL, p);
		try {
			adapter.updateBlockRecord(record);
		}
		catch (IOException e) {
			memMap.dbError(e);
		}
		return true;
	}

	@Override
	public MemoryBlockType getType() {
		return subBlocks.get(0).getType();
	}

	@Override
	public boolean isOverlay() {
		return startAddress.getAddressSpace().isOverlaySpace();
	}

	public byte getByte(long offset) throws MemoryAccessException {
		rejectMappedRead();
		if (isNativeReadAvailable() && canRouteToNative(offset, 1)) {
			byte[] one = new byte[1];
			if (readNative(offset, one, 0, 1) == 1) {
				return one[0];
			}
		}
		SubMemoryBlock subBlock = getSubBlock(offset);
		try {
			return subBlock.getByte(offset);
		}
		catch (IOException e) {
			checkValid(); 		 // may have changed without lock
			memMap.dbError(e);
		}
		return 0;
	}

	public int getBytes(long offset, byte[] b, int off, int len)
			throws IndexOutOfBoundsException, MemoryAccessException {
		rejectMappedRead();
		if (off < 0 || off + len > b.length) {
			throw new IndexOutOfBoundsException();
		}
		if (offset < 0 || offset >= length) {
			throw new IndexOutOfBoundsException();
		}

		len = (int) Math.min(len, length - offset);

		if (len > 0 && isNativeReadAvailable() && canRouteToNative(offset, len)) {
			if (readNative(offset, b, off, len) == len) {
				return len;
			}
		}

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
			memMap.dbError(e);
		}

		return totalCopied;
	}

	/**
	 * Returns whether the native resolver may serve reads of this block: the kernel is loaded, a
	 * native buffer manager exists, the block is initialized or mapped. A block whose first
	 * sub-block is uninitialized never qualifies, because the Java sub-block walk owns that
	 * semantic. A mapped block qualifies since C5d: the kernel serves its mapped spans through
	 * the mapped records it derives from the persisted rows.
	 * 
	 * @return true if reads of this block may be attempted through the native resolver
	 */
	private boolean isNativeReadAvailable() {
		if (memMap.getNativeBufferMgrHandle() == 0) {
			return false;
		}
		if (!isInitialized() && !isMapped()) {
			return false;
		}
		if (isMapped() && MemoryMapDB.isMappedOracleForTests()) {
			// Test-tree oracle mode: mapped spans read through the Java walk only.
			return false;
		}
		return getNativeView() != null;
	}

	/**
	 * Returns whether a range may be served by the kernel. An uninitialized span forces the Java
	 * sub-block walk: the kernel answers an uninitialized span with zeros, which is not what the
	 * Java path reports. A mapped span is served by the kernel since C5d through its registered
	 * mapped records.
	 * <p>
	 * A file-bytes span is served from the unmodified chain of the file it was cut from, which
	 * only answers for the bytes that were never overwritten. C7 removed the Java stay for a span
	 * that can name no window in the original chains: such a read fails explicitly
	 * ({@link IllegalStateException}) instead of being silently re-read in Java.
	 * 
	 * @param offset offset of the read within this block
	 * @param len length of the read
	 * @return true if the range touches no span that the kernel must not serve
	 */
	private boolean canRouteToNative(long offset, int len) {
		long end = offset + len;
		int index = indexOfSubBlockAt(offset);
		if (index < 0) {
			return false;
		}
		for (; index < subBlocks.size(); index++) {
			SubMemoryBlock subBlock = subBlocks.get(index);
			if (subBlock.getStartingOffset() >= end) {
				break;
			}
			if (!subBlock.isMapped() && !subBlock.isInitialized()) {
				return false;
			}
			if (subBlock instanceof FileBytesSubMemoryBlock fileBytesSubBlock &&
				fileBytesSubBlock.getNativeSegments() == null) {
				throw new IllegalStateException(
					"T1: native read of a FileBytes span with no chain window at block " + id +
						" offset " + offset + "; the Java read fallback was removed (C7)");
			}
		}
		return true;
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
	 * Reads a range through the kernel. A {@code -12} (not-in-block) answer is the one defined
	 * split that stays in Java: an uninitialized span has no bytes to read, and the Java
	 * sub-block walk owns that semantic (it throws "Attempted to read from uninitialized
	 * block"). Every fault is an explicit failure (C7): the read is never re-run in Java.
	 * 
	 * @param offset offset of the read within this block
	 * @param b destination array
	 * @param off destination offset
	 * @param len requested length
	 * @return the number of bytes the kernel wrote, or -1 if the range is an uninitialized span
	 */
	private int readNative(long offset, byte[] b, int off, int len)
			throws MemoryAccessException {
		long mgr = memMap.getNativeBufferMgrHandle();
		int blockId = (int) id;
		NativeMemoryView view = getNativeView();
		if (view == null || mgr == 0) {
			throw new IllegalStateException(
				"T1: native single-block read unavailable for block " + blockId);
		}
		if (!pushNativeImage(view, mgr, blockId)) {
			int code = view.lastErrorCode();
			if (isMapped()) {
				throw mappedFailure("read", code);
			}
			throw new IllegalStateException(
				"native read image unavailable for block " + blockId + " (gn_mem code " + code +
					": " + NativeMemoryView.describe(code) + ")");
		}
		if (hasMappedSubBlocks() && !memMap.ensureMappedSourceImages(this)) {
			throw mappedFailure("read", NativeMemoryView.GN_MEM_MAPPED_UNSUPPORTED);
		}
		int count = view.getInto(mgr, blockId, offset, b, off, len);
		switch (nativeOutcome(count, len)) {
			case NATIVE_OUTCOME_SERVED:
				NATIVE_SERVED_READS.incrementAndGet();
				NATIVE_SERVED_BYTES.addAndGet(len);
				return count;
			case NATIVE_OUTCOME_GAP:
				// -12: the kernel answered that the request lies outside what the image can serve
				// (an uninitialized span), writing nothing. That semantic belongs to the Java
				// sub-block walk. For a block that carries a mapped window the gap means the
				// mapped side state is missing: an explicit failure, never a silent Java re-read
				// (C5d), whether the window is the whole block or the later span of a mixed one.
				if (hasMappedSubBlocks()) {
					throw mappedFailure("read", count);
				}
				return -1;
			default:
				if (isMapped()) {
					throw mappedFailure("read", count);
				}
				throw new IllegalStateException(
					"native single-block read failed for block " + blockId + " (gn_mem code " +
						count + ": " + NativeMemoryView.describe(count) + ")");
		}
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
		long mgr = memMap.getNativeBufferMgrHandle();
		int blockId = (int) id;
		NativeMemoryView view = getNativeView();
		if (view == null || mgr == 0) {
			// no native runtime at all: an explicit failure, never a Java rewrite
			if (isMapped()) {
				throw mappedFailure("write", NativeMemoryView.GN_MEM_MAPPED_UNSUPPORTED);
			}
			throw new IllegalStateException(
				"native single-block write unavailable for block " + blockId);
		}
		if (!pushNativeImage(view, mgr, blockId)) {
			int code = view.lastErrorCode();
			if (isMapped()) {
				throw mappedFailure("write", code);
			}
			throw new IllegalStateException(
				"native write image unavailable for block " + blockId + " (gn_mem code " + code +
					": " + NativeMemoryView.describe(code) + ")");
		}
		if (hasMappedSubBlocks() && !memMap.ensureMappedSourceImages(this)) {
			throw mappedFailure("write", NativeMemoryView.GN_MEM_MAPPED_UNSUPPORTED);
		}
		int count = view.putInto(mgr, blockId, offset, b, off, len);
		if (count == len) {
			NATIVE_SERVED_WRITES.incrementAndGet();
			NATIVE_SERVED_WRITE_BYTES.addAndGet(len);
			memMap.refreshFileBytesAfterNativeWrite(this);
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
			if (isMapped()) {
				throw mappedFailure("write", count);
			}
			throw new MemoryAccessException(
				"native single-block write is not served at block " + blockId
					+ " (gn_mem code " + count + ": " + NativeMemoryView.describe(count) + ")");
		}
		if (isMapped()) {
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
			NativeImageSources.bind(this, mgr);
			boolean pushed = sameManager ? view.reload(mgr, blockId, subs)
					: view.attach(mgr, blockId, subs);
			if (pushed) {
				nativeImageAttached = true;
				nativeImageHandle = mgr;
				nativeImageStale = false;
				pushNativeProjectionKeys(view, mgr, blockId, subs);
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
	 * Enrols this block's spans in the kernel's initialized-address
	 * projection (LS-2 DA123 route C): pushes the block's space, base
	 * offset and permissions, then one opaque long-key range per
	 * {@code subs} entry -- {@code [getKey(firstByte), getKey(lastByte)+1)}
	 * from the address map, the single implementation of address-key
	 * arithmetic. The kernel stores and sorts these longs; it never
	 * derives one. {@code subs} is in block-offset order, which is the
	 * alignment the kernel's span-key array contract requires.
	 * <p>
	 * Best-effort by design: the projection feeds a future consumer
	 * (code-unit merge), never the read path this push exists for, so any
	 * failure -- an address the map refuses, an overflow at a space end --
	 * leaves the block simply absent from the projection (the kernel
	 * clears pushed keys on every attach/reload) and reads unaffected.
	 * <p>
	 * Must be called while holding the lock of this block, immediately
	 * after a successful image push.
	 */
	private void pushNativeProjectionKeys(NativeMemoryView view, long mgr, int blockId,
			NativeMemoryView.SubSpec[] subs) {
		try {
			Address start = startAddress;
			AddressMap addrMap = memMap.getAddressMap();
			int perm = (isRead() ? 1 : 0) | (isWrite() ? 2 : 0) | (isExecute() ? 4 : 0);
			long[] keys = new long[subs.length * 2];
			for (int i = 0; i < subs.length; i++) {
				NativeMemoryView.SubSpec sub = subs[i];
				long lo = addrMap.getKey(start.add(sub.blockOffset()), true);
				long hi = addrMap.getKey(start.add(sub.blockOffset() + sub.byteLen() - 1), true) + 1;
				keys[2 * i] = lo;
				keys[2 * i + 1] = hi;
			}
			view.setBlockAddr(mgr, blockId, start.getAddressSpace().getSpaceID(),
				start.getOffset(), perm);
			view.setSpanKeys(mgr, blockId, keys);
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
	 * chain of its own.  A sub-block that can name no window (see
	 * {@link #canRouteToNative(long, int)}) still contributes exactly one entry, marked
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
		long mgr = memMap.getNativeBufferMgrHandle();
		if (view == null || mgr == 0) {
			return false;
		}
		return pushNativeImage(view, mgr, (int) id);
	}

	protected long getBlockOffset(Address addr) throws MemoryAccessException {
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

	public void invalidate() {
		invalid = true;
		detachNativeImage(); // this block is gone, so the kernel should not keep its image
	}

	// ---- package-private state adapters used only by the test-tree structure oracle ----

	MemoryMapDBAdapter getStructureAdapter() {
		return adapter;
	}

	DBRecord getStructureRecord() {
		return record;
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
		invalidate();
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
		memMap.runStructure(new NativeMemoryView.StructOp(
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

		record.setLongValue(MemoryMapDBAdapter.START_ADDR_COL, addrMap.getKey(newStartAddr, true));
		if (newStartAddr instanceof SegmentedAddress) {
			SegmentedAddress imageBase = (SegmentedAddress) memMap.getAddressMap().getImageBase();
			int baseSegment = imageBase.getSegment();
			int segment = ((SegmentedAddress) startAddress).getSegment();
			record.setIntValue(MemoryMapDBAdapter.SEGMENT_COL, segment - baseSegment);
		}
		adapter.updateBlockRecord(record);
	}

	/**
	 * Splits this block at {@code addr} through the kernel (C7). The caller re-reads the block
	 * list afterwards; the kernel's committed rows are the only result.
	 */
	void split(Address addr) throws IOException, MemoryBlockException {
		memMap.runStructure(new NativeMemoryView.StructOp(
			NativeMemoryView.GN_MEM_STRUCT_SPLIT, (int) id, -1,
			addr.subtract(startAddress), (byte) 0, 0));
	}

	void initializeBlock(byte initialValue) throws IOException, MemoryBlockException {
		memMap.runStructure(new NativeMemoryView.StructOp(
			NativeMemoryView.GN_MEM_STRUCT_TO_INITIALIZED, (int) id, -1, 0, initialValue, 0));
	}

	void join(MemoryBlockDB memBlock2) throws IOException, MemoryBlockException {
		memMap.runStructure(new NativeMemoryView.StructOp(
			NativeMemoryView.GN_MEM_STRUCT_JOIN, (int) id, (int) memBlock2.id, 0, (byte) 0, 0));
	}

	void uninitializeBlock() throws IOException, MemoryBlockException {
		memMap.runStructure(new NativeMemoryView.StructOp(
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

	@Override
	public List<MemoryBlockSourceInfo> getSourceInfos() {
		List<MemoryBlockSourceInfo> infos = new ArrayList<>(subBlocks.size());
		for (SubMemoryBlock subBlock : subBlocks) {
			infos.add(subBlock.getSourceInfo(this));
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

	@Override
	public String toString() {
		StringBuilder buf = new StringBuilder();
		buf.append(getName());
		buf.append("(");
		Address start = getStart();
		buf.append(start.toString());
		buf.append(" - ");
		buf.append(getEnd().toString());
		AddressSpace space = start.getAddressSpace();
		if (space instanceof OverlayAddressSpace os) {
			buf.append(", overlays: ");
			buf.append(os.getOverlayedSpace().getName());
		}
		buf.append(")");
		return buf.toString();
	}

}

