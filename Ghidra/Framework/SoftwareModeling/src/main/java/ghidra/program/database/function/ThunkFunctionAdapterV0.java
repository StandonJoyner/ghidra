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

import ghidra.program.database.map.AddressMap;
import ghidra.util.exception.VersionException;

import java.io.IOException;

import db.*;

public class ThunkFunctionAdapterV0 extends ThunkFunctionAdapter {

	final static int SCHEMA_VERSION = 0;

	private Table table;

	/**
	 * 
	 * @param dbHandle
	 * @param addrMap
	 * @param create
	 * @throws VersionException
	 * @throws IOException
	 */
	ThunkFunctionAdapterV0(DBHandle dbHandle, AddressMap addrMap, boolean create)
			throws VersionException, IOException {
		super(addrMap);
		if (create) {
			table =
				dbHandle.createTable(THUNK_FUNCTIONS_TABLE_NAME, THUNK_FUNCTION_SCHEMA,
					new int[] { LINKED_FUNCTION_ID_COL });
		}
		else {
			table = dbHandle.getTable(THUNK_FUNCTIONS_TABLE_NAME);
			if (table == null) {
				throw new VersionException(true);
			}
			int version = table.getSchema().getVersion();
			if (version != SCHEMA_VERSION) {
				throw new VersionException(VersionException.NEWER_VERSION, false);
			}
		}
	}

	@Override
	int getRecordCount() {
		return table.getRecordCount();
	}

	@Override
	RecordIterator iterateThunkRecords() throws IOException {
		RecordIterator it = table.iterator();
		if (FunctionNativeRowSwitch.isEnabled()) {
			// LS-6 M2 (D2): full scan, counted in rowReads only — the decoder that
			// serves these rows is chosen inside db.NativeTableStorage.
			FunctionNativeRowSwitch.recordRowRead();
		}
		return it;
	}

	@Override
	RecordIterator iterateThunkRecords(long linkedFunctionKey) throws IOException {
		Field field = new LongField(linkedFunctionKey);
		RecordIterator it =
			table.indexIterator(LINKED_FUNCTION_ID_COL, field, field, true);
		if (FunctionNativeRowSwitch.isEnabled()) {
			FunctionNativeRowSwitch.recordRowRead();
			// LS-6 M2 (D2): this read is the one place in the slice that asks for an
			// index stream, so it is the only place that can report the decode split.
			// Thunk Functions#0 is a 0x33 index, a shape the kernel serves (design
			// §3.2), so ghidra.db.nativeL2IndexRow decides which decoder is asked.
			FunctionNativeRowSwitch.recordIndexDecode(NativeIndexFieldIterator.isEnabled());
		}
		return it;
	}

	@Override
	DBRecord getThunkRecord(long functionKey) throws IOException {
		return table.getRecord(functionKey);
	}

	@Override
	void removeThunkRecord(long functionKey) throws IOException {
		if (!FunctionNativeRowSwitch.isEnabled()) {
			table.deleteRecord(functionKey);
			return;
		}
		try {
			table.deleteRecord(functionKey);
		}
		catch (IOException e) {
			// LS-6 M2 (D5): counted and rethrown, never swallowed.
			FunctionNativeRowSwitch.recordDeleteRefused();
			throw e;
		}
	}

	@Override
	void updateThunkRecord(DBRecord rec) throws IOException {
		putRecordCounted(rec);
	}

	@Override
	DBRecord createThunkRecord(long thunkFunctionId, long referencedFunctionId) throws IOException {
		DBRecord rec = THUNK_FUNCTION_SCHEMA.createRecord(thunkFunctionId);
		rec.setField(LINKED_FUNCTION_ID_COL, new LongField(referencedFunctionId));
		putRecordCounted(rec);
		return rec;
	}

	/**
	 * LS-6 M2 (D2): route one thunk row write through the switch gate. The index
	 * maintenance for {@code Thunk Functions#0} happens inside
	 * {@code Table.putRecord}, so a successful call counts one row write and one
	 * index maintenance is expected in the db package's global counters; both are
	 * only observed, never driven, from here.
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

}
