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

import java.io.IOException;

import db.*;
import ghidra.program.database.data.DataTypeManagerDB;
import ghidra.program.database.map.AddressMap;
import ghidra.program.model.listing.Function;
import ghidra.program.model.symbol.SourceType;
import ghidra.util.exception.VersionException;

class FunctionAdapterV3 extends FunctionAdapter {

	//
	// This version introduces the Return Storage column which will be upgraded by the
	// {@link FunctionManagerDB#programReady(int, int, ghidra.util.task.TaskMonitor)}
	// process. The parameter-offset column has been dropped in favor of using the 
	// calling convention to determine this value.  The following function flags
	// were added:  customer storage flag, signature source type
	//

	final static int SCHEMA_VERSION = 3;

	private Table table;

	/**
	 * 
	 * @param dbHandle
	 * @param addrMap
	 * @param create
	 * @throws VersionException
	 * @throws IOException
	 */
	FunctionAdapterV3(DBHandle dbHandle, AddressMap addrMap, boolean create)
			throws VersionException, IOException {
		super(addrMap);
		if (create) {
			table = dbHandle.createTable(FUNCTIONS_TABLE_NAME, FUNCTION_SCHEMA);
		}
		else {
			table = dbHandle.getTable(FUNCTIONS_TABLE_NAME);
			if (table == null) {
				throw new VersionException("Missing Table: " + FUNCTIONS_TABLE_NAME);
			}
			int version = table.getSchema().getVersion();
			if (version != SCHEMA_VERSION) {
				if (version < SCHEMA_VERSION) {
					throw new VersionException(true);
				}
				throw new VersionException(VersionException.NEWER_VERSION, false);
			}
		}
	}

	/**
	 * @see ghidra.program.database.function.FunctionAdapter#deleteTable(db.DBHandle)
	 */
	@Override
	protected void deleteTable(DBHandle handle) throws IOException {
		throw new UnsupportedOperationException();
	}

	/**
	 * @see ghidra.program.database.function.FunctionAdapter#getRecordCount()
	 */
	@Override
	int getRecordCount() {
		return table.getRecordCount();
	}

	/**
	 * @see ghidra.program.database.function.FunctionAdapter#removeFunctionRecord(long)
	 */
	@Override
	void removeFunctionRecord(long functionKey) throws IOException {
		if (!FunctionNativeRowSwitch.isEnabled()) {
			table.deleteRecord(functionKey);
			return;
		}
		try {
			table.deleteRecord(functionKey);
		}
		catch (IOException e) {
			// LS-6 M2 (D5): a refused row delete is counted and rethrown, never
			// swallowed, so the caller sees the same failure it would without the
			// switch (contract §10.7 rollback clause).
			FunctionNativeRowSwitch.recordDeleteRefused();
			throw e;
		}
	}

	/**
	 * LS-6 M2 (D2): route one row write through the switch gate. While the switch
	 * is off this is exactly the previous {@code table.putRecord} call; while it is
	 * on the successful write is counted and a refused one is counted and
	 * rethrown.
	 * @param rec row to write
	 * @throws IOException if the storage layer refuses the row
	 */
	private void putRecordCounted(DBRecord rec) throws IOException {
		if (!FunctionNativeRowSwitch.isEnabled()) {
			table.putRecord(rec);
			return;
		}
		try {
			table.putRecord(rec);
		}
		catch (IOException e) {
			FunctionNativeRowSwitch.recordWriteRefused();
			throw e;
		}
		FunctionNativeRowSwitch.recordRowWrite();
	}

	/**
	 * @see ghidra.program.database.function.FunctionAdapter#getFunctionRecord(long)
	 */
	@Override
	DBRecord getFunctionRecord(long functionKey) throws IOException {
		return table.getRecord(functionKey);
	}

	/**
	 * @see ghidra.program.database.function.FunctionAdapter#updateFunctionRecord(db.DBRecord)
	 */
	@Override
	void updateFunctionRecord(DBRecord functionRecord) throws IOException {
		putRecordCounted(functionRecord);
	}

	/**
	 * @see ghidra.program.database.function.FunctionAdapter#createFunctionRecord(ghidra.program.model.symbol.Scope, long)
	 */
	@Override
	DBRecord createFunctionRecord(long symbolID, long returnDataTypeId) throws IOException {
		DBRecord rec = FUNCTION_SCHEMA.createRecord(symbolID);
		rec.setByteValue(FUNCTION_FLAGS_COL, getSignatureSourceFlagBits(SourceType.DEFAULT));
		rec.setLongValue(RETURN_DATA_TYPE_ID_COL, returnDataTypeId);
		rec.setByteValue(CALLING_CONVENTION_ID_COL,
			DataTypeManagerDB.UNKNOWN_CALLING_CONVENTION_ID);
		rec.setIntValue(STACK_PURGE_COL, Function.UNKNOWN_STACK_DEPTH_CHANGE);
		putRecordCounted(rec);
		return rec;
	}

	/**
	 * @see ghidra.program.database.function.FunctionAdapter#iterateFunctionRecords()
	 */
	@Override
	RecordIterator iterateFunctionRecords() throws IOException {
		RecordIterator it = table.iterator();
		if (FunctionNativeRowSwitch.isEnabled()) {
			// LS-6 M2 (D2): counted after the iterator was created, so a failed
			// iterator construction is not reported as a read. A full scan is
			// counted in rowReads only; which decoder serves its rows is decided
			// inside db.NativeTableStorage and is not observable from here.
			FunctionNativeRowSwitch.recordRowRead();
		}
		return it;
	}

	/**
	 * @see ghidra.program.database.function.FunctionAdapter#translateRecord(db.DBRecord)
	 */
	@Override
	DBRecord translateRecord(DBRecord record) {
		throw new UnsupportedOperationException();
	}

	@Override
	int getVersion() {
		return SCHEMA_VERSION;
	}

}
