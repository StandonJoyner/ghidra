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
/*
 * Created on Sep 16, 2003
 *
 * To change the template for this generated file go to
 * Window&gt;Preferences&gt;Java&gt;Code Generation&gt;Code and Comments
 */
package ghidra.program.database.references;

import java.io.IOException;
import java.util.Iterator;

import db.*;
import ghidra.program.database.DbCache;
import ghidra.program.database.ProgramDB;
import ghidra.program.database.map.AddressMap;
import ghidra.program.model.address.Address;
import ghidra.program.model.symbol.*;

/**
 * 
 *
 * To change the template for this generated type comment go to
 * Window&gt;Preferences&gt;Java&gt;Code Generation&gt;Code and Comments
 */
class BigRefListV0 extends RefList {

	/**
	 * Exact prefix of the to-side dynamic tables (design §4.4.7). Both prefixes are
	 * literals on purpose: a loose {@code contains("BigRefList")} match would also
	 * catch names that are not dynamic tables of this domain.
	 */
	static final String BIG_REFLIST_PREFIX = "BigRefList_";

	/**
	 * Exact prefix of the from-side dynamic tables (design §4.4.7).
	 */
	static final String FROM_BIG_REFLIST_PREFIX = "FromBigRefList_";

	static final Schema BIG_REFS_SCHEMA = new Schema(1, "RefID",
		new Field[] { LongField.INSTANCE, ByteField.INSTANCE, ByteField.INSTANCE,
			ByteField.INSTANCE, LongField.INSTANCE, LongField.INSTANCE },
		new String[] { "Address", "Flags", "Type", "OpIndex", "SymbolID", "Offset" });

	static final int ADDRESS_COL = 0;
	private static int FLAGS_COL = 1;
	private static int TYPE_COL = 2;
	private static int OPINDEX_COL = 3;
	private static int SYMBOL_ID_COL = 4;
	private static int OFFSET_COL = 5;

	private byte refLevel = -1;
	private Table table;
	private DBRecord record;

	/**
	 * Creates a new BigRefListV0 and adds it to the cache
	 * @param address address associated with this list
	 * @param adapter entry record storage adapter
	 * @param addrMap address map for encoding/decoding addresses
	 * @param program associated Program
	 * @param cache RefList object cache
	 * @param isFrom true for from-adapter use, false for to-adapter use
	 * @return a new BigRefListV0 that has been added to the cache
	 * @throws IOException if database IO error occurs
	 */
	static BigRefListV0 createNew(Address address, RecordAdapter adapter, AddressMap addrMap,
			ProgramDB program, boolean isFrom) throws IOException {
		return new BigRefListV0(address, adapter, addrMap, program, isFrom);
	}

	/**
	 * Creates a new BigRefListV0 from an existing record and adds it to the cache
	 * @param rec existing refList record
	 * @param adapter entry record storage adapter
	 * @param addrMap address map for encoding/decoding addresses
	 * @param program associated Program
	 * @param cache RefList object cache
	 * @param isFrom true for from-adapter use, false for to-adapter use
	 * @return a new BigRefListV0 that has been added to the cache
	 * @throws IOException if database IO error occurs
	 */
	static BigRefListV0 createExisting(DBRecord rec, RecordAdapter adapter, AddressMap addrMap,
			ProgramDB program, boolean isFrom) throws IOException {
		return new BigRefListV0(rec, adapter, addrMap, program, isFrom);
	}

	private BigRefListV0(Address address, RecordAdapter adapter, AddressMap addrMap,
			ProgramDB program, boolean isFrom) throws IOException {

		super(addrMap.getKey(address, true), address, adapter, addrMap, program, isFrom);
		record = (isFrom ? FromAdapter.FROM_REFS_SCHEMA : ToAdapter.TO_REFS_SCHEMA).createRecord(key);
		if (!isFrom) {
			record.setByteValue(ToAdapter.REF_LEVEL_COL, (byte) -1);
		}
		table = program.getDBHandle()
				.createTable(getTableName(), BIG_REFS_SCHEMA, new int[] { ADDRESS_COL });
	}

	private BigRefListV0(DBRecord rec, RecordAdapter adapter, AddressMap addrMap, ProgramDB program,
			boolean isFrom) throws IOException {

		super(rec.getKey(), addrMap.decodeAddress(rec.getKey()), adapter, addrMap, program, isFrom);
		if (rec.getBinaryData(ToAdapter.REF_DATA_COL) != null) {
			throw new IllegalArgumentException("Invalid reference record");
		}
		table = program.getDBHandle().getTable(getTableName());
		if (table == null) {
			throw new IOException(
				"BigRefList table not found for " + address + " (" + getTableName() + ")");
		}
		if (!isFrom) {
			refLevel = rec.getByteValue(ToAdapter.REF_LEVEL_COL);
		}
		record = rec;
	}

	private String getTableName() {
		return tableName(key, isFrom);
	}

	/**
	 * Exact dynamic table name for a main-row key (design §4.4.7).
	 * <p>
	 * The suffix is {@link Long#toHexString(long)} of the key <i>bit pattern</i>, so
	 * a negative key yields 16 {@code f}-led characters ({@code -2} →
	 * {@code fffffffffffffffe}) and remains a legal name. No sign test is applied
	 * here and none may be added (design §4.4.8): {@code ffffffffffffffff} is a legal
	 * address key, so a {@code key >= 0} predicate would misjudge real rows as
	 * orphans.
	 * @param key main-row key (address map key)
	 * @param isFrom true for a {@code FromBigRefList_*} table, false for {@code BigRefList_*}
	 * @return the exact table name
	 */
	static String tableName(long key, boolean isFrom) {
		return (isFrom ? FROM_BIG_REFLIST_PREFIX : BIG_REFLIST_PREFIX) + Long.toHexString(key);
	}

	@Override
	public RefList checkRefListSize(DbCache<RefList> cache, int newSpaceRequired) {
		return this;
	}

	@Override
	protected boolean refresh(DBRecord rec) {
		return false;
	}

	@Override
	void addRef(Address fromAddr, Address toAddr, RefType refType, int opIndex, long symbolID,
			boolean isPrimary, SourceType source, boolean isOffset, boolean isShift,
			long offsetOrShift) throws IOException {

		appendRef(fromAddr, toAddr, opIndex, refType, source, isPrimary, symbolID, isOffset,
			isShift, offsetOrShift);
		updateRecord();
	}

	synchronized void addRefs(ReferenceIterator refIter) throws IOException {
		while (refIter.hasNext()) {
			Reference ref = refIter.next();
			boolean isPrimary = ref.isPrimary();
			long symbolID = ref.getSymbolID();
			boolean isOffset = false;
			boolean isShifted = false;
			long offsetOrShift = 0;
			if (ref instanceof MemReferenceDB) {
				MemReferenceDB memRef = (MemReferenceDB) ref;
				isOffset = memRef.isOffset();
				isShifted = memRef.isShifted();
				offsetOrShift = memRef.getOffsetOrShift();
			}
			appendRef(ref.getFromAddress(), ref.getToAddress(), ref.getOperandIndex(),
				ref.getReferenceType(), ref.getSource(), isPrimary, symbolID, isOffset, isShifted,
				offsetOrShift);

		}
		updateRecord();
	}

	synchronized void addRefs(Reference[] refs) throws IOException {
		for (Reference ref : refs) {

			boolean isPrimary = ref.isPrimary();
			long symbolID = ref.getSymbolID();
			boolean isOffset = false;
			boolean isShifted = false;
			long offsetOrShift = 0;
			if (ref instanceof MemReferenceDB) {
				MemReferenceDB memRef = (MemReferenceDB) ref;
				isOffset = memRef.isOffset();
				isShifted = memRef.isShifted();
				offsetOrShift = memRef.getOffsetOrShift();
			}

			appendRef(ref.getFromAddress(), ref.getToAddress(), ref.getOperandIndex(),
				ref.getReferenceType(), ref.getSource(), isPrimary, symbolID, isOffset, isShifted,
				offsetOrShift);

		}
		updateRecord();
	}

	private void appendRef(Address fromAddr, Address toAddr, int opIndex, RefType refType,
			SourceType source, boolean isPrimary, long symbolID, boolean isOffset,
			boolean isShifted, long offsetOrShift) throws IOException {

		if (!isFrom) {
			byte level = getRefLevel(refType);
			if (level > refLevel) {
				refLevel = level;
			}
		}
		long id = table.getMaxKey() + 1;
		if (id < 0) {
			id = 0;
		}
		DBRecord refRec = BIG_REFS_SCHEMA.createRecord(id);
		refRec.setLongValue(ADDRESS_COL, addrMap.getKey(isFrom ? toAddr : fromAddr, true));
		RefListFlagsV0 flags =
			new RefListFlagsV0(isPrimary, isOffset, symbolID >= 0, isShifted, source);
		refRec.setByteValue(FLAGS_COL, flags.getValue());
		refRec.setByteValue(TYPE_COL, refType.getValue());
		refRec.setByteValue(OPINDEX_COL, (byte) opIndex);
		refRec.setLongValue(SYMBOL_ID_COL, symbolID);
		refRec.setLongValue(OFFSET_COL, offsetOrShift);
		putRefRecord(refRec);
	}

	/**
	 * LS-7 M2 (W5): route one dynamic-row append through the switch gate. While the
	 * switch is off this is exactly the previous {@code table.putRecord} call; while
	 * it is on the append is counted only after the storage call returned, and a
	 * refused append is counted with {@code storage-io} and rethrown unchanged
	 * (design §4.4.5). The {@code Address} index is maintained by the storage call
	 * itself, so the index maintenance write is not counted a second time.
	 * @param refRec dynamic row to append
	 * @throws IOException if the storage layer refuses the row
	 */
	private void putRefRecord(DBRecord refRec) throws IOException {
		if (!ReferenceNativeRowSwitch.isEnabled()) {
			table.putRecord(refRec);
			return;
		}
		try {
			table.putRecord(refRec);
		}
		catch (IOException e) {
			ReferenceNativeRowSwitch.recordWriteRefused(ReferenceNativeRowSwitch.REFUSE_STORAGE_IO);
			throw e;
		}
		ReferenceNativeRowSwitch.recordRowWrite();
	}

	private ReferenceDB getRef(DBRecord rec) {
		long symbolID = -1;
		long addr = rec.getLongValue(ADDRESS_COL);

		RefListFlagsV0 flags = new RefListFlagsV0(rec.getByteValue(FLAGS_COL));
		RefType refType = RefTypeFactory.get(rec.getByteValue(TYPE_COL));
		byte opIndex = rec.getByteValue(OPINDEX_COL);

		SourceType source = flags.getSource();

		long offsetOrShift = 0;

		if (flags.hasSymbolID()) {
			symbolID = rec.getLongValue(SYMBOL_ID_COL);
		}
		Address from = isFrom ? address : addrMap.decodeAddress(addr);
		Address to = isFrom ? addrMap.decodeAddress(addr) : address;
		if (flags.isOffsetRef() || flags.isShiftRef()) {
			offsetOrShift = rec.getLongValue(OFFSET_COL);
			if (flags.isShiftRef()) {
				return new ShiftedReferenceDB(program, from, to, refType, opIndex, source,
					flags.isPrimary(), symbolID, (int) offsetOrShift);
			}
			return new OffsetReferenceDB(program, from, to, refType, opIndex, source,
				flags.isPrimary(), symbolID, offsetOrShift);
		}
		else if (to.isExternalAddress()) {
			return new ExternalReferenceDB(program, from, to, refType, opIndex, source);
		}
		else if (from.equals(Address.EXT_FROM_ADDRESS)) {
			return new EntryPointReferenceDB(from, to, refType, opIndex, source, flags.isPrimary(),
				symbolID);
		}
		else if (to.isStackAddress()) {
			return new StackReferenceDB(program, from, to, refType, opIndex, source,
				flags.isPrimary(), symbolID);
		}
		return new MemReferenceDB(program, from, to, refType, opIndex, source, flags.isPrimary(),
			symbolID);
	}

	@Override
	synchronized Reference[] getAllRefs() throws IOException {
		Reference[] refs = new Reference[getNumRefs()];
		ReferenceIterator it = getRefs();
		for (int i = 0; i < refs.length; i++) {
			refs[i] = it.next();
		}
		return refs;
	}

	@Override
	int getNumRefs() {
		return table.getRecordCount();
	}

	@Override
	boolean hasReference(int opIndex) throws IOException {
		if (!isFrom) {
			return false;
		}
		ReferenceIterator it = getRefs();
		while (it.hasNext()) {
			Reference ref = it.next();
			if (ref.getOperandIndex() == opIndex) {
				return true;
			}
		}
		return false;
	}

	@Override
	synchronized Reference getPrimaryRef(int opIndex) throws IOException {
		if (!isFrom) {
			return null;
		}
		RecordIterator iterator = table.iterator();
		while (iterator.hasNext()) {
			DBRecord rec = iterator.next();
			if (rec.getByteValue(OPINDEX_COL) != opIndex) {
				continue;
			}
			RefListFlagsV0 flags = new RefListFlagsV0(rec.getByteValue(FLAGS_COL));
			if (flags.isPrimary()) {
				return getRef(rec);
			}
		}
		return null;
	}

	@Override
	synchronized ReferenceDB getRef(Address refAddress, int opIndex) throws IOException {
		LongField addrField = new LongField(addrMap.getKey(refAddress, false));
		Field[] indexEntries = table.findRecords(addrField, ADDRESS_COL);
		// LS-7 M2 read side (design §4.4.2): this is the one wired index read on the
		// dynamic table's #0 sibling, so it feeds rowReads and the decode split. The
		// split follows the same switch the index stream itself follows; it is
		// evidence, never a path selector.
		ReferenceNativeRowSwitch.recordRowRead();
		ReferenceNativeRowSwitch.recordIndexDecode(NativeIndexFieldIterator.isEnabled());
		for (Field id : indexEntries) {
			DBRecord rec = table.getRecord(id);
			if (rec.getByteValue(OPINDEX_COL) == (byte) opIndex) {
				return getRef(rec);
			}
		}
		return null;
	}

	@Override
	synchronized ReferenceIterator getRefs() throws IOException {
		RefIterator iterator = new RefIterator();
		// LS-7 M2 read side (design §4.4.2): a full scan counts rowReads only and is
		// never guessed into the decode buckets.
		ReferenceNativeRowSwitch.recordRowRead();
		return iterator;
	}

	@Override
	boolean isEmpty() {
		return table == null || table.getRecordCount() == 0;
	}

	@Override
	byte getReferenceLevel() {
		return refLevel;
	}

	@Override
	synchronized void removeAll() throws IOException {
		deleteAllRows();
		deleteDynamicTable();
		table = null;
		// The main-row delete is counted on the adapter side (W2/W4); counting it
		// here as well would report the same clear twice (design §4.4.3 note).
		adapter.removeRecord(key);
		refLevel = -1;
		setInvalid();
	}

	/**
	 * LS-7 M2 (W7): clear the dynamic table. One successful {@code deleteAll} that
	 * actually removed rows counts one {@code rowDeletes}; destroying the table is
	 * left to Java and is never counted as a row delete (design §4.4.3 W7 note).
	 * Both calls are only refusal channels, so an {@code IOException} is counted
	 * per storage call and rethrown unchanged (design §4.4.5).
	 * @throws IOException if the storage layer refuses the clear
	 */
	private void deleteAllRows() throws IOException {
		if (!ReferenceNativeRowSwitch.isEnabled()) {
			table.deleteAll();
			return;
		}
		int rowsBefore = table.getRecordCount();
		try {
			table.deleteAll();
		}
		catch (IOException e) {
			ReferenceNativeRowSwitch
					.recordDeleteRefused(ReferenceNativeRowSwitch.REFUSE_STORAGE_IO);
			throw e;
		}
		if (rowsBefore > 0) {
			ReferenceNativeRowSwitch.recordRowDelete();
		}
	}

	private void deleteDynamicTable() throws IOException {
		if (!ReferenceNativeRowSwitch.isEnabled()) {
			program.getDBHandle().deleteTable(table.getName());
			return;
		}
		try {
			program.getDBHandle().deleteTable(table.getName());
		}
		catch (IOException e) {
			ReferenceNativeRowSwitch
					.recordDeleteRefused(ReferenceNativeRowSwitch.REFUSE_STORAGE_IO);
			throw e;
		}
	}

	/**
	 * LS-7 M2 (W6): delete one dynamic row through the switch gate. A refused
	 * delete is counted with {@code storage-io} and rethrown; a successful one is
	 * counted after the storage call returned, and only when a row actually went
	 * away (design §4.4.5).
	 * @param id primary key of the dynamic row
	 * @throws IOException if the storage layer refuses the delete
	 */
	private void deleteRefRecord(Field id) throws IOException {
		if (!ReferenceNativeRowSwitch.isEnabled()) {
			table.deleteRecord(id);
			return;
		}
		boolean deleted;
		try {
			deleted = table.deleteRecord(id);
		}
		catch (IOException e) {
			ReferenceNativeRowSwitch
					.recordDeleteRefused(ReferenceNativeRowSwitch.REFUSE_STORAGE_IO);
			throw e;
		}
		if (deleted) {
			ReferenceNativeRowSwitch.recordRowDelete();
		}
	}

	@Override
	synchronized boolean removeRef(Address deleteAddr, int opIndex) throws IOException {
		LongField addrField = new LongField(addrMap.getKey(deleteAddr, false));
		for (Field id : table.findRecords(addrField, ADDRESS_COL)) {
			DBRecord rec = table.getRecord(id);
			if (rec.getByteValue(OPINDEX_COL) == (byte) opIndex) {
				deleteRefRecord(id);
				if (table.getRecordCount() == 0) {
					removeAll();
				}
				else {
					if (!isFrom) {
						byte level = getRefLevel(RefTypeFactory.get(rec.getByteValue(TYPE_COL)));
						if (refLevel <= level) {
							// get the new highest ref level
							refLevel = findHighestRefLevel(refLevel);
						}
					}
					updateRecord();
				}
				return true;
			}
		}
		return false;
	}

	private byte findHighestRefLevel(byte currentRefLevel) throws IOException {
		byte maxLevel = (byte) -1;
		ReferenceIterator it = getRefs();
		while (it.hasNext()) {
			Reference ref = it.next();
			byte level = getRefLevel(ref.getReferenceType());
			if (maxLevel < level) {
				maxLevel = level;
			}
			if (level >= currentRefLevel) {
				return level;
			}
		}
		return maxLevel;
	}

	@Override
	synchronized boolean setPrimary(Reference ref, boolean isPrimary) throws IOException {
		int opIndex = ref.getOperandIndex();
		Address changeAddr = isFrom ? ref.getToAddress() : ref.getFromAddress();
		LongField addrField = new LongField(addrMap.getKey(changeAddr, false));
		for (Field id : table.findRecords(addrField, ADDRESS_COL)) {
			DBRecord rec = table.getRecord(id);
			if (rec.getByteValue(OPINDEX_COL) == (byte) opIndex) {
				RefListFlagsV0 flags = new RefListFlagsV0(rec.getByteValue(FLAGS_COL));
				if (flags.isPrimary() == isPrimary) {
					return false; // change not required
				}
				flags.setPrimary(isPrimary);
				rec.setByteValue(FLAGS_COL, flags.getValue());
				table.putRecord(rec);
				return true;
			}
		}
		return false;
	}

	@Override
	synchronized boolean setSymbolID(Reference ref, long symbolID) throws IOException {
		boolean hasSymbolID = symbolID >= 0;
		int opIndex = ref.getOperandIndex();
		Address changeAddr = isFrom ? ref.getToAddress() : ref.getFromAddress();
		LongField addrField = new LongField(addrMap.getKey(changeAddr, false));
		for (Field id : table.findRecords(addrField, ADDRESS_COL)) {
			DBRecord rec = table.getRecord(id);
			if (rec.getByteValue(OPINDEX_COL) == (byte) opIndex) {
				RefListFlagsV0 flags = new RefListFlagsV0(rec.getByteValue(FLAGS_COL));
				if (flags.hasSymbolID() == hasSymbolID &&
					symbolID == rec.getLongValue(SYMBOL_ID_COL)) {
					return false; // change not required
				}
				flags.setHasSymbolID(hasSymbolID);
				rec.setLongValue(SYMBOL_ID_COL, symbolID);
				table.putRecord(rec);
				return true;
			}
		}
		return false;
	}

	@Override
	synchronized void updateRefType(Address changeAddr, int opIndex, RefType refType)
			throws IOException {
		boolean updateRefLevel = false;
		byte newLevel = getRefLevel(refType);
		if (!isFrom) {
			updateRefLevel = (newLevel != refLevel);
		}
		LongField addrField = new LongField(addrMap.getKey(changeAddr, false));
		for (Field id : table.findRecords(addrField, ADDRESS_COL)) {
			DBRecord rec = table.getRecord(id);
			if (rec.getByteValue(OPINDEX_COL) == (byte) opIndex) {
				if (refType.getValue() == rec.getByteValue(TYPE_COL)) {
					return; // change not required
				}
				rec.setByteValue(TYPE_COL, refType.getValue());
				table.putRecord(rec);

				if (updateRefLevel) {
					if (newLevel > refLevel) {
						refLevel = newLevel;
					}
					else {
						refLevel = findHighestRefLevel((byte) -1);
					}
					updateRecord();
				}
				break;
			}
		}
	}

	private void updateRecord() throws IOException {
		record.setIntValue(ToAdapter.REF_COUNT_COL, table.getRecordCount());
		record.setBinaryData(ToAdapter.REF_DATA_COL, null);
		if (!isFrom) {
			record.setByteValue(ToAdapter.REF_LEVEL_COL, refLevel);
		}
		adapter.putRecord(record);
	}

	static byte getRefLevel(RefType rt) {
		if (rt == RefType.EXTERNAL_REF) {
			return (byte) SymbolUtilities.EXT_LEVEL;
		}
		if (rt.isCall()) {
			return (byte) SymbolUtilities.SUB_LEVEL;
		}
		if (rt.isData() || rt.isIndirect()) {
			return (byte) SymbolUtilities.DAT_LEVEL;
		}
		if (rt.isFlow()) {
			return (byte) SymbolUtilities.LAB_LEVEL;
		}
		return (byte) SymbolUtilities.UNK_LEVEL;
	}

	class RefIterator implements ReferenceIterator {

		private RecordIterator recIter;

		RefIterator() throws IOException {
			recIter = table.iterator();
		}

		@Override
		public boolean hasNext() {
			try {
				return recIter.hasNext();
			}
			catch (IOException e) {
				program.dbError(e);
			}
			return false;
		}

		@Override
		public Reference next() {
			try {
				if (hasNext()) {
					return getRef(recIter.next());
				}
			}
			catch (IOException e) {
				program.dbError(e);
			}
			return null;
		}

		@Override
		public void remove() {
			throw new UnsupportedOperationException();
		}

		@Override
		public Iterator<Reference> iterator() {
			return this;
		}
	}
}
