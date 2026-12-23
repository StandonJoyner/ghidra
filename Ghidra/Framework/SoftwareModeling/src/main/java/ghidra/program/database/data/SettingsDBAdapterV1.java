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
package ghidra.program.database.data;

import java.io.IOException;
import java.util.*;

import org.apache.commons.lang3.StringUtils;

import db.*;
import ghidra.util.exception.CancelledException;
import ghidra.util.exception.VersionException;
import ghidra.util.task.TaskMonitor;

/**
 * Version 1 implementation for the accessing the data type settings database table.
 * This version stores settings name as an index in each record which corresponds 
 * to an entry in the into a second table for
 */
class SettingsDBAdapterV1 extends SettingsDBAdapter {

	private final short MIN_NAME_INDEX = 1; // first assigned name index value

	// Default Settings Columns
	static final int V1_SETTINGS_ASSOCIATION_ID_COL = 0; // e.g., Address-key, Datatype-ID
	static final int V1_SETTINGS_NAME_INDEX_COL = 1; // short
	static final int V1_SETTINGS_LONG_VALUE_COL = 2;
	static final int V1_SETTINGS_STRING_VALUE_COL = 3;

	private static int V1_SCHEMA_VERSION = 1;
	private static int V1_NAMES_SCHEMA_VERSION = 1;

	static final Schema V1_SETTINGS_SCHEMA = new Schema(V1_SCHEMA_VERSION, "SettingsID",
		new Field[] { LongField.INSTANCE, ShortField.INSTANCE, LongField.INSTANCE,
			StringField.INSTANCE },
		new String[] { "AssociationID", "Settings Name Index", "Long Value", "String Value" });

	static final Schema V1_NAME_TABLE_SCHEMA = new Schema(V1_NAMES_SCHEMA_VERSION, "NameIndex",
		new Field[] { StringField.INSTANCE },
		new String[] { "Settings Name" });

	static final int V1_NAME_COL = 0;

	private Table settingsTable;
	private Table settingsNameTable;

	private HashMap<Short, String> nameIndexMap;
	private HashMap<String, Short> nameStringMap;

	SettingsDBAdapterV1(String tableName, DBHandle handle, boolean create)
			throws VersionException, IOException {
		String nameTableName = tableName + " Names";
		if (create) {
			settingsTable =
				handle.createTable(tableName, V1_SETTINGS_SCHEMA,
					new int[] { V1_SETTINGS_ASSOCIATION_ID_COL });
			settingsNameTable =
				handle.createTable(nameTableName, V1_NAME_TABLE_SCHEMA);
		}
		else {
			settingsTable = handle.getTable(tableName);
			if (settingsTable == null) {
				throw new VersionException("Missing Table: " + tableName);
			}
			int ver = settingsTable.getSchema().getVersion();
			if (ver != V1_SCHEMA_VERSION) {
				throw new VersionException(ver < V1_SCHEMA_VERSION);
			}
			settingsNameTable = handle.getTable(nameTableName);
			if (settingsNameTable == null ||
				settingsNameTable.getSchema().getVersion() != V1_NAMES_SCHEMA_VERSION) {
				throw new VersionException("Missing expected table: " + nameTableName);
			}
		}
	}

	@Override
	String getTableName() {
		return settingsTable.getName();
	}

	@Override
	DBRecord createSettingsRecord(long associationId, String name, String strValue,
			long longValue) throws IOException {

		DBRecord record = V1_SETTINGS_SCHEMA.createRecord(settingsTable.getKey());
		record.setLongValue(V1_SETTINGS_ASSOCIATION_ID_COL, associationId);
		record.setShortValue(V1_SETTINGS_NAME_INDEX_COL, assignNameIndexValue(name));
		record.setString(V1_SETTINGS_STRING_VALUE_COL, strValue);
		record.setLongValue(V1_SETTINGS_LONG_VALUE_COL, longValue);
		settingsTable.putRecord(record);
		if (countsMainTable()) {
			// LS-5d M2 W1: main-table row write (design §4.1 M2). Counter only: the
			// putRecord above is the production write and stays untouched.
			SettingsNativeRowSwitch.recordRowWrite();
		}
		return record;
	}

	@Override
	public Field[] getSettingsKeys(long associationId) throws IOException {
		return getSettingsKeys(associationId, true);
	}

	@Override
	Field[] getSettingsKeysForDeletion(long associationId) throws IOException {
		// LS-5d M2: caller=nonMigrated.removeAllSettingsRecords /
		// nonMigrated.removeSettingsRecord. Same index read, but a delete path, so
		// it must not move rowReads (design §3.6/§4.2).
		return getSettingsKeys(associationId, false);
	}

	/**
	 * LS-5d M2 R1: {@code Table.findRecords(Field,int)} through the main table's
	 * {@code #0} index sibling. Only the {@code migrated} caller tag is counted.
	 * @param associationId association ID to look up
	 * @param migrated true for a read path M2 will re-route, false for a delete path
	 * @return matching row keys
	 * @throws IOException if the index read fails
	 */
	private Field[] getSettingsKeys(long associationId, boolean migrated) throws IOException {
		Field[] keys = settingsTable.findRecords(new LongField(associationId),
			V1_SETTINGS_ASSOCIATION_ID_COL);
		if (migrated && countsMainTable()) {
			SettingsNativeRowSwitch.recordRowRead();
			SettingsNativeRowSwitch.recordIndexDecode(NativeIndexFieldIterator.isEnabled());
		}
		return keys;
	}

	@Override
	void removeAllSettingsRecords(long associationId) throws IOException {
		Field[] keys = getSettingsKeysForDeletion(associationId);
		if (keys.length > 0 && countsMainTable()) {
			// LS-5d M2 W6: bulk clear; the per-row deletes are counted by W4 below.
			SettingsNativeRowSwitch.recordBulkClear();
		}
		for (Field key : keys) {
			removeSettingsRecord(key.getLongValue());
		}
	}

	@Override
	boolean removeSettingsRecord(long settingsID) throws IOException {
		boolean deleted = settingsTable.deleteRecord(settingsID);
		if (deleted && countsMainTable()) {
			// LS-5d M2 W4: row delete by row key; a miss counts nothing.
			SettingsNativeRowSwitch.recordRowDelete();
		}
		return deleted;
	}

	@Override
	boolean removeSettingsRecord(long associationId, String name) throws IOException {
		short nameIndex = getNameIndex(name);
		if (nameIndex < MIN_NAME_INDEX) {
			return false; // no such name defined
		}
		for (Field key : getSettingsKeysForDeletion(associationId)) {
			DBRecord rec = getSettingsRecord(key.getLongValue(), false);
			if (nameIndex == rec.getShortValue(V1_SETTINGS_NAME_INDEX_COL)) {
				if (settingsTable.deleteRecord(key) && countsMainTable()) {
					// LS-5d M2 W5: row delete by association + name.
					SettingsNativeRowSwitch.recordRowDelete();
				}
				return true;
			}
		}
		return false;
	}

	@Override
	String[] getSettingsNames(long associationId) throws IOException {
		ArrayList<String> list = new ArrayList<>();
		for (Field key : getSettingsKeys(associationId)) {
			DBRecord rec = getSettingsRecord(key.getLongValue(), true);
			list.add(getSettingName(rec));
		}
		String[] names = new String[list.size()];
		return list.toArray(names);
	}

	@Override
	void addAllValues(String name, Set<String> set) throws IOException {
		short nameIndex = getNameIndex(name);
		if (nameIndex < MIN_NAME_INDEX) {
			return; // no such name defined
		}
		RecordIterator recIter = settingsTable.iterator();
		// LS-5d M2: caller=nonMigrated.addAllValues. Suggestion-value collection is
		// a full scan, not one of the indexed read paths, so it moves fullScans only
		// and never rowReads (design §3.2/§3.6).
		if (countsMainTable()) {
			SettingsNativeRowSwitch.recordFullScan();
		}
		while (recIter.hasNext()) {
			DBRecord rec = recIter.next();
			if (nameIndex == rec.getShortValue(V1_SETTINGS_NAME_INDEX_COL)) {
				String s = rec.getString(V1_SETTINGS_STRING_VALUE_COL);
				if (!StringUtils.isBlank(s)) {
					set.add(s);
				}
			}
		}
	}

	private void initNameMaps() throws IOException {
		if (nameIndexMap != null) {
			return;
		}
		nameIndexMap = new HashMap<>();
		nameStringMap = new HashMap<>();
		// LS-5d M2: caller=nonMigrated.initNameMaps. The name table has no index and
		// no getRecord(long) reader, so its only iterator stays uncounted
		// (design §3.6/§4.2).
		RecordIterator it = settingsNameTable.iterator();
		while (it.hasNext()) {
			DBRecord nameRec = it.next();
			short nameIndex = (short) nameRec.getKey();
			String name = nameRec.getString(V1_NAME_COL);
			nameIndexMap.put(nameIndex, name);
			nameStringMap.put(name, nameIndex);
		}
	}

	private short assignNameIndexValue(String name) throws IOException {
		initNameMaps();
		Short nameIndex = nameStringMap.get(name);
		if (nameIndex != null) {
			return nameIndex;
		}

		// 1 is the first assigned name key value which allows for short cast
		long key = Math.max(MIN_NAME_INDEX, settingsNameTable.getKey());
		if (key == Short.MAX_VALUE) {
			// 32766 should be way more than enough unique setting names
			throw new IOException("Too many settings names defined");
		}

		// Add new name record
		nameIndex = (short) key;
		DBRecord nameRec = V1_NAME_TABLE_SCHEMA.createRecord(key);
		nameRec.setString(V1_NAME_COL, name);
		settingsNameTable.putRecord(nameRec);
		if (countsNameTable()) {
			// LS-5d M2 W8: name-table intern row. This point is only reached on a
			// miss, so a repeated name never moves the counter (design §1.2 K2).
			SettingsNativeRowSwitch.recordNameWrite();
		}

		nameIndexMap.put(nameIndex, name);
		nameStringMap.put(name, nameIndex);

		return nameIndex;
	}

	@Override
	String getSettingName(DBRecord normalizedRecord) throws IOException {
		initNameMaps();
		short nameIndex = normalizedRecord.getShortValue(SettingsDBAdapter.SETTINGS_NAME_INDEX_COL);
		return nameIndexMap.get(nameIndex);
	}

	@Override
	void invalidateNameCache() {
		nameIndexMap = null;
		nameStringMap = null;
	}

	/**
	 * Get previously assigned name index.
	 * @param name setting name
	 * @return name index or a value less than {@code #MIN_NAME_INDEX} if not defined
	 * @throws IOException if an IO error occurs
	 */
	private short getNameIndex(String name) throws IOException {
		initNameMaps();
		Short index = nameStringMap.get(name);
		if (index == null) {
			return -1; // undefined name
		}
		return index;
	}

	@Override
	DBRecord getSettingsRecord(long settingsID) throws IOException {
		return getSettingsRecord(settingsID, true);
	}

	@Override
	DBRecord getSettingsRecordForDeletion(long settingsID) throws IOException {
		// LS-5d M2: caller=nonMigrated.removeAllSettingsRecords (clearAllSettings).
		return getSettingsRecord(settingsID, false);
	}

	/**
	 * LS-5d M2 R2: {@code Table.getRecord(long)}. The count is taken at this table
	 * touch, so a SettingsCache hit above the adapter never moves rowReads
	 * (design §3.6/§4.2).
	 * @param settingsID row key
	 * @param migrated true for a read path M2 will re-route, false for a delete path
	 * @return the row or null
	 * @throws IOException if the row read fails
	 */
	private DBRecord getSettingsRecord(long settingsID, boolean migrated) throws IOException {
		DBRecord rec = settingsTable.getRecord(settingsID);
		if (migrated && countsMainTable()) {
			SettingsNativeRowSwitch.recordRowRead();
		}
		return rec;
	}

	@Override
	DBRecord getSettingsRecord(long associationId, String name) throws IOException {
		short nameIndex = getNameIndex(name);
		if (nameIndex < MIN_NAME_INDEX) {
			return null; // not found - name not defined
		}
		for (Field key : getSettingsKeys(associationId)) {
			DBRecord rec = getSettingsRecord(key.getLongValue(), true);
			if (rec.getShortValue(V1_SETTINGS_NAME_INDEX_COL) == nameIndex) {
				return rec;
			}
		}
		return null;
	}

	@Override
	void updateSettingsRecord(DBRecord record) throws IOException {
		if (getSettingName(record) == null) {
			throw new IOException("Record refers to invalid setting name index value");
		}
		settingsTable.putRecord(record);
		if (countsMainTable()) {
			// LS-5d M2 W2: whole-record rewrite.
			SettingsNativeRowSwitch.recordRowWrite();
		}
	}

	@Override
	DBRecord updateSettingsRecord(long associationId, String name, String strValue, long longValue)
			throws IOException {

		strValue = StringUtils.isBlank(strValue) ? null : strValue.trim();

		DBRecord record = getSettingsRecord(associationId, name);
		if (record == null) {
			return createSettingsRecord(associationId, name, strValue, longValue);
		}

		String recStrValue = record.getString(V1_SETTINGS_STRING_VALUE_COL);
		long recLongValue = record.getLongValue(V1_SETTINGS_LONG_VALUE_COL);

		if (recLongValue != longValue || !Objects.equals(recStrValue, strValue)) {
			record.setString(V1_SETTINGS_STRING_VALUE_COL, strValue);
			record.setLongValue(V1_SETTINGS_LONG_VALUE_COL, longValue);
			settingsTable.putRecord(record);
			if (countsMainTable()) {
				// LS-5d M2 W3: value update (the miss branch delegates to W1).
				SettingsNativeRowSwitch.recordRowWrite();
			}
			return record;
		}
		return null;
	}

	@Override
	int getRecordCount() {
		return settingsTable.getRecordCount();
	}

	@Override
	RecordIterator getRecords() throws IOException {
		RecordIterator it = settingsTable.iterator();
		if (countsMainTable()) {
			// LS-5d M2 R3, caller=migrated: a full scan counts rowReads only; which
			// decoder serves its rows is decided inside db.NativeTableStorage and is
			// not observable from here (design §3.6).
			SettingsNativeRowSwitch.recordRowRead();
		}
		return it;
	}

	@Override
	RecordIterator getRecords(long minAssociationId, long maxAssociationId) throws IOException {
		RecordIterator it = settingsTable.indexIterator(V1_SETTINGS_ASSOCIATION_ID_COL,
			new LongField(minAssociationId),
			new LongField(maxAssociationId), true);
		if (countsMainTable()) {
			// LS-5d M2 R4, caller=migrated: the range read goes through <main>#0.
			SettingsNativeRowSwitch.recordRowRead();
			SettingsNativeRowSwitch.recordIndexDecode(NativeIndexFieldIterator.isEnabled());
		}
		return it;
	}

	/**
	 * LS-5d M2: true when the switch classifies the main Settings table. The two
	 * name tables classify as {@code DT_SETTINGS_NAMES} but have no production
	 * R1/R2/R4 caller (no index, and {@code initNameMaps} is their only iterator),
	 * so they are wired as no-ops (design §3.6 entry-to-table mapping).
	 * @return true when this table is the counted main Settings shape
	 */
	private boolean countsMainTable() {
		return SettingsNativeRowSwitch.forSchema(settingsTable.getSchema()) ==
			SettingsNativeRowSwitch.Table.DT_SETTINGS;
	}

	/**
	 * LS-5d M2: true when the switch classifies the name table. Only the intern
	 * write is wired for it; it has no index and no production getRecord reader
	 * (design §3.6 entry-to-table mapping).
	 * @return true when this table is the counted Settings name shape
	 */
	private boolean countsNameTable() {
		return SettingsNativeRowSwitch.forSchema(settingsNameTable.getSchema()) ==
			SettingsNativeRowSwitch.Table.DT_SETTINGS_NAMES;
	}

	@Override
	void delete(long minAssociationId, long maxAssociationId, TaskMonitor monitor) throws CancelledException, IOException {
		DBFieldIterator it = settingsTable.indexKeyIterator(V1_SETTINGS_ASSOCIATION_ID_COL,
			new LongField(minAssociationId), new LongField(maxAssociationId), true);
		if (countsMainTable()) {
			// LS-5d M2 W7: one range-delete call; each removed row is counted by W4's
			// per-row counter through deleteRecord below.
			SettingsNativeRowSwitch.recordRangeDelete();
		}
		while (it.hasNext()) {
			monitor.checkCancelled();
			if (settingsTable.deleteRecord(it.next()) && countsMainTable()) {
				SettingsNativeRowSwitch.recordRowDelete();
			}
		}
	}

}
