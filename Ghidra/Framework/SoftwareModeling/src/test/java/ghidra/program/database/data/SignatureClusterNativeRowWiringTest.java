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

import static org.junit.Assert.*;

import java.util.ArrayList;
import java.util.List;

import org.junit.After;
import org.junit.Before;
import org.junit.Test;

import db.ByteField;
import db.DBHandle;
import db.DBRecord;
import db.Schema;
import db.Table;
import generic.test.AbstractGenericTest;

/**
 * LS-5c M2: product wiring of {@link DataTypeSignatureNativeRowSwitch}.
 * <p>
 * These tests run on a memory {@link DBHandle} ({@code getNativeHandle()==0}),
 * so they pin the adapter contract without a DLL:
 * <ul>
 * <li>switch off: {@code Calling Conventions} takes the stock Java write, the
 * record count is kept and the row reads back;</li>
 * <li>switch on with no native buffer manager: the seam refuses without side
 * effects and the adapter falls back to the Java write (no loss);</li>
 * <li>the two long-key tables are unaffected by the signature switch (A2).</li>
 * </ul>
 * The native leg itself is covered by {@code db.NativeFieldKeyRowWiringTest} on
 * a real native buffer manager.
 */
public class SignatureClusterNativeRowWiringTest extends AbstractGenericTest {

	private static final String SWITCH = DataTypeSignatureNativeRowSwitch.ENABLED_PROP;
	/** Forcing the Java buffer manager makes the fallback branch deterministic. */
	private static final String BUFFERMGR_SWITCH = "ghidra.db.nativeBufferMgr.enabled";

	private String savedSwitch;

	@Before
	public void disableSwitch() {
		savedSwitch = System.getProperty(SWITCH);
		System.setProperty(SWITCH, "false");
	}

	@After
	public void restoreSwitch() {
		if (savedSwitch == null) {
			System.clearProperty(SWITCH);
		}
		else {
			System.setProperty(SWITCH, savedSwitch);
		}
	}

	@Test
	public void switchOffWritesCallingConventionsThroughJava() throws Exception {
		DBHandle db = new DBHandle();
		try {
			Table table = createCcTable(db);
			assertNull("switch off must not classify the table",
				DataTypeSignatureNativeRowSwitch.forSchema(table.getSchema()));

			CallingConventionDBAdapterV0 adapter =
				new CallingConventionDBAdapterV0(db, "", false);
			byte id = addCallingConvention(db, adapter, "ls5c_alpha");

			assertEquals("the first free calling-convention id",
				CallingConventionDBAdapter.FIRST_CALLING_CONVENTION_ID, id);
			assertEquals("the Java path must keep the record count", 1,
				table.getRecordCount());
			assertEquals("ls5c_alpha", adapter.getCallingConventionName(id));
		}
		finally {
			db.close();
		}
	}

	@Test
	public void switchOnWithoutNativeFallsBackWithoutLosingTheRow() throws Exception {
		System.setProperty(SWITCH, "true");
		String savedBufferMgr = System.getProperty(BUFFERMGR_SWITCH);
		System.setProperty(BUFFERMGR_SWITCH, "false");
		DBHandle db = new DBHandle();
		try {
			Table table = createCcTable(db);
			assertEquals("switch on must classify the table",
				DataTypeSignatureNativeRowSwitch.Table.CALLING_CONVENTIONS,
				DataTypeSignatureNativeRowSwitch.forSchema(table.getSchema()));

			// With no native buffer manager the seam must refuse before any state
			// change (zero side effects).
			DBRecord probe = table.getSchema().createRecord(
				new ByteField(CallingConventionDBAdapter.FIRST_CALLING_CONVENTION_ID));
			probe.setString(CallingConventionDBAdapterV0.V0_CALLING_CONVENTION_NAME_COL,
				"probe");
			long tx = db.startTransaction();
			try {
				assertFalse("no native buffer manager means the Java path",
					table.putRecordNativeFieldKey(probe));
			}
			finally {
				db.endTransaction(tx, false);
			}
			assertEquals("a refused seam must not change the count", 0,
				table.getRecordCount());

			CallingConventionDBAdapterV0 adapter =
				new CallingConventionDBAdapterV0(db, "", false);
			byte id = addCallingConvention(db, adapter, "ls5c_alpha");

			assertEquals("the adapter must fall back to the Java write", 1,
				table.getRecordCount());
			assertEquals("ls5c_alpha", adapter.getCallingConventionName(id));
		}
		finally {
			db.close();
			if (savedBufferMgr == null) {
				System.clearProperty(BUFFERMGR_SWITCH);
			}
			else {
				System.setProperty(BUFFERMGR_SWITCH, savedBufferMgr);
			}
		}
	}

	@Test
	public void signatureSwitchDoesNotChangeLongKeyRowPath() throws Exception {
		List<String> off = longKeyLeg("false");
		List<String> on = longKeyLeg("true");
		assertEquals("FD/FP must not change path with the signature switch", off, on);
	}

	private static List<String> longKeyLeg(String switchValue) throws Exception {
		System.setProperty(SWITCH, switchValue);
		DBHandle db = new DBHandle();
		try {
			Table fd = createTable(db, FunctionDefinitionDBAdapter.FUNCTION_DEF_TABLE_NAME,
				FunctionDefinitionDBAdapterV2.V2_FUN_DEF_SCHEMA);
			Table fp = createTable(db, FunctionParameterAdapter.PARAMETER_TABLE_NAME,
				FunctionParameterAdapterV1.V1_PARAMETER_SCHEMA);

			long tx = db.startTransaction();
			try {
				fd.putRecord(fdRecord(1L, "f1"));
				fp.putRecord(fpRecord(1L, 1L));
			}
			finally {
				db.endTransaction(tx, true);
			}

			List<String> rows = new ArrayList<>();
			rows.add("fd=" + fd.getRecordCount() + ":" + fd.getRecord(1L).getString(
				FunctionDefinitionDBAdapterV2.V2_FUNCTION_DEF_NAME_COL));
			rows.add("fp=" + fp.getRecordCount() + ":" + fp.getRecord(1L).getString(
				FunctionParameterAdapterV1.V1_PARAMETER_NAME_COL));
			return rows;
		}
		finally {
			db.close();
		}
	}

	private static Table createCcTable(DBHandle db) throws Exception {
		return createTable(db, CallingConventionDBAdapter.CALLING_CONVENTION_TABLE_NAME,
			CallingConventionDBAdapterV0.V0_CALLING_CONVENTION_SCHEMA);
	}

	private static Table createTable(DBHandle db, String name, Schema schema) throws Exception {
		long tx = db.startTransaction();
		try {
			return db.createTable(name, schema);
		}
		finally {
			db.endTransaction(tx, true);
		}
	}

	private static byte addCallingConvention(DBHandle db, CallingConventionDBAdapterV0 adapter,
			String name) throws Exception {
		long tx = db.startTransaction();
		try {
			return adapter.getCallingConventionId(name, n -> {
				// no event in this unit test
			});
		}
		finally {
			db.endTransaction(tx, true);
		}
	}

	private static DBRecord fdRecord(long key, String name) {
		Schema schema = FunctionDefinitionDBAdapterV2.V2_FUN_DEF_SCHEMA;
		DBRecord record = schema.createRecord(key);
		record.setString(FunctionDefinitionDBAdapterV2.V2_FUNCTION_DEF_NAME_COL, name);
		record.setNull(FunctionDefinitionDBAdapterV2.V2_FUNCTION_DEF_COMMENT_COL);
		record.setLongValue(FunctionDefinitionDBAdapterV2.V2_FUNCTION_DEF_CAT_ID_COL, 0L);
		record.setLongValue(FunctionDefinitionDBAdapterV2.V2_FUNCTION_DEF_RETURN_ID_COL, 0L);
		record.setByteValue(FunctionDefinitionDBAdapterV2.V2_FUNCTION_DEF_FLAGS_COL, (byte) 0);
		record.setByteValue(FunctionDefinitionDBAdapterV2.V2_FUNCTION_DEF_CALLCONV_COL,
			(byte) 0);
		record.setLongValue(FunctionDefinitionDBAdapterV2.V2_FUNCTION_DEF_SOURCE_ARCHIVE_ID_COL,
			-1L);
		record.setLongValue(FunctionDefinitionDBAdapterV2.V2_FUNCTION_DEF_UNIVERSAL_DT_ID_COL, key);
		record.setLongValue(FunctionDefinitionDBAdapterV2.V2_FUNCTION_DEF_SOURCE_SYNC_TIME_COL,
			1_700_000_000_000L);
		record.setLongValue(FunctionDefinitionDBAdapterV2.V2_FUNCTION_DEF_LAST_CHANGE_TIME_COL,
			1_700_000_000_100L);
		return record;
	}

	private static DBRecord fpRecord(long key, long parentId) {
		Schema schema = FunctionParameterAdapterV1.V1_PARAMETER_SCHEMA;
		DBRecord record = schema.createRecord(key);
		record.setLongValue(FunctionParameterAdapterV1.V1_PARAMETER_PARENT_ID_COL, parentId);
		record.setLongValue(FunctionParameterAdapterV1.V1_PARAMETER_DT_ID_COL, 100L);
		record.setString(FunctionParameterAdapterV1.V1_PARAMETER_NAME_COL, "p" + key);
		record.setNull(FunctionParameterAdapterV1.V1_PARAMETER_COMMENT_COL);
		record.setIntValue(FunctionParameterAdapterV1.V1_PARAMETER_ORDINAL_COL, 0);
		record.setIntValue(FunctionParameterAdapterV1.V1_PARAMETER_DT_LENGTH_COL, -1);
		return record;
	}
}
