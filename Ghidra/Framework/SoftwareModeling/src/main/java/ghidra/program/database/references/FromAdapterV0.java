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

import java.io.IOException;

import db.*;
import db.util.ErrorHandler;
import ghidra.program.database.ProgramDB;
import ghidra.program.database.map.*;
import ghidra.program.model.address.*;
import ghidra.util.exception.VersionException;

class FromAdapterV0 extends FromAdapter {

	private DBHandle handle;
	private Table table;
	private AddressMap addrMap;
	private ErrorHandler errHandler;

	FromAdapterV0(DBHandle handle, boolean create, AddressMap addrMap, ErrorHandler errHandler)
			throws IOException, VersionException {
		this.handle = handle;
		this.addrMap = addrMap;
		this.errHandler = errHandler;
		if (create) {
			table = handle.createTable(FROM_REFS_TABLE_NAME, FROM_REFS_SCHEMA);
		}
		else {
			table = handle.getTable(FROM_REFS_TABLE_NAME);
			if (table == null) {
				throw new VersionException("Missing Table: " + FROM_REFS_TABLE_NAME);
			}
			else if (table.getSchema().getVersion() != 0) {
				throw new VersionException(VersionException.NEWER_VERSION, false);
			}
		}
	}

	@Override
	public RefList createRefList(ProgramDB program, Address from)
			throws IOException {
		return RefListV0.createNew(from, this, addrMap, program, true);
	}

	@Override
	public RefList getRefList(ProgramDB program, Address from, long fromAddr) throws IOException {
		DBRecord rec = table.getRecord(fromAddr);
		if (rec != null) {
			if (rec.getBinaryData(REF_DATA_COL) == null) {
				return BigRefListV0.createExisting(rec, this, addrMap, program, true);
			}
			return RefListV0.instantiateExisting(rec, this, addrMap, program, true);
		}
		return null;
	}

	@Override
	boolean hasRefFrom(long fromAddr) throws IOException {
		return table.hasRecord(fromAddr);
	}

	@Override
	public DBRecord createRecord(long key, int numRefs, byte refLevel, byte[] refData)
			throws IOException {
		DBRecord rec = FROM_REFS_SCHEMA.createRecord(key);
		rec.setIntValue(REF_COUNT_COL, numRefs);
		rec.setBinaryData(REF_DATA_COL, refData);
		putRowRecord(rec);
		return rec;
	}

	@Override
	public DBRecord getRecord(long key) throws IOException {
		return table.getRecord(key);
	}

	@Override
	public void putRecord(DBRecord record) throws IOException {
		putRowRecord(record);
	}

	@Override
	public void removeRecord(long key) throws IOException {
		deleteRowRecord(key);
	}

	/**
	 * LS-7 M2 (W1): route one FROM REFS row write through the switch gate. While the
	 * switch is off this is exactly the previous {@code table.putRecord} call; while
	 * it is on the write is counted only after the storage call returned, and a
	 * refused write is counted with {@code storage-io} and rethrown unchanged
	 * (design §4.4.5).
	 * @param record row to write
	 * @throws IOException if the storage layer refuses the row or the NULL sentinel
	 *             has no paired dynamic table
	 */
	private void putRowRecord(DBRecord record) throws IOException {
		if (!ReferenceNativeRowSwitch.isEnabled()) {
			table.putRecord(record);
			return;
		}
		requireDynamicTableForNullData(record);
		try {
			table.putRecord(record);
		}
		catch (IOException e) {
			ReferenceNativeRowSwitch.recordWriteRefused(ReferenceNativeRowSwitch.REFUSE_STORAGE_IO);
			throw e;
		}
		ReferenceNativeRowSwitch.recordRowWrite();
	}

	/**
	 * LS-7 M2 (design §4.4.6): a main row whose {@code Ref Data} is NULL is the
	 * sentinel for a dynamic table, so it may only be written while that table
	 * exists. The check never rewrites the row: NULL is passed through untouched,
	 * never normalised to an empty blob.
	 * <p>
	 * The table name is the exact string built by {@link BigRefListV0#tableName}
	 * (no hardcoding, no prefix guessing), so a negative key keeps its 16-character
	 * {@code f} bit pattern (design §4.4.7/§4.4.8).
	 * @param record row about to be written
	 * @throws IOException if the paired dynamic table is missing
	 */
	private void requireDynamicTableForNullData(DBRecord record) throws IOException {
		if (record.getBinaryData(REF_DATA_COL) != null) {
			return;
		}
		String dynamicTable = BigRefListV0.tableName(record.getKey(), true);
		if (handle.getTable(dynamicTable) != null) {
			return;
		}
		ReferenceNativeRowSwitch
				.recordWriteRefused(ReferenceNativeRowSwitch.REFUSE_NULL_SENTINEL_NO_DYNTABLE);
		throw new IOException(
			"Ref Data is NULL but the paired table " + dynamicTable + " does not exist");
	}

	/**
	 * LS-7 M2 (W2): delete one FROM REFS row through the switch gate. A refused
	 * delete is counted and rethrown; a successful one that removed a row is
	 * counted after the storage call returned (design §4.4.5).
	 * @param key row key
	 * @throws IOException if the storage layer refuses the delete
	 */
	private void deleteRowRecord(long key) throws IOException {
		if (!ReferenceNativeRowSwitch.isEnabled()) {
			table.deleteRecord(key);
			return;
		}
		boolean deleted;
		try {
			deleted = table.deleteRecord(key);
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
	AddressIterator getFromIterator(boolean forward) throws IOException {
		return new AddressKeyAddressIterator(new AddressKeyIterator(table, addrMap, forward),
			forward, addrMap, errHandler);
	}

	@Override
	AddressIterator getFromIterator(Address startAddr, boolean forward) throws IOException {
		return new AddressKeyAddressIterator(
			new AddressKeyIterator(table, addrMap, startAddr, forward), forward, addrMap,
			errHandler);
	}

	@Override
	AddressIterator getFromIterator(AddressSetView set, boolean forward) throws IOException {
		return new AddressKeyAddressIterator(
			new AddressKeyIterator(table, addrMap, set, set.getMinAddress(), forward), forward,
			addrMap, errHandler);
	}

	@Override
	int getRecordCount() {
		return table.getRecordCount();
	}
}
