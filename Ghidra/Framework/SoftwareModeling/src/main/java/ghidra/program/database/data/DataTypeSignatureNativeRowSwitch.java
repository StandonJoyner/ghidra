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

import db.ByteField;
import db.Field;
import db.IntField;
import db.LongField;
import db.Schema;
import db.StringField;

/**
 * LS-5c feature switch for the native signature-cluster row path
 * ({@code ghidra.db.nativeDataTypeSignatureRowCodec.enabled}, default off).
 * <p>
 * M1 shipped the switch and the schema classifier only. M2 (2026-12-19 ruling
 * A2/B1) binds {@code Calling Conventions} only: when the switch is on,
 * {@code CallingConventionDBAdapterV0} writes through the kernel field-key
 * writer ({@link db.Table#putRecordNativeFieldKey(db.DBRecord)}); when it is
 * off, or the kernel writer is unavailable, the stock Java B+ tree takes the
 * write, so the product default is unchanged (contract §10.5 rollback clause).
 * <p>
 * The two long-key tables ({@code Function Definitions} and
 * {@code Function Parameters}) are already served by the global
 * {@code ghidra.db.nativeTable.*} switches, so this switch deliberately does
 * not change their storage path (ruling A2: routing them here on switch-off
 * would contradict "switch off behaves exactly as today"). Their body codec
 * also stays the Java {@code DBRecordCodec}; what the kernel owns for them is
 * the <b>kernel row write</b> (the native table put), not a native body encoder.
 * That wording is the one used by the M2 evidence and tests.
 */
final class DataTypeSignatureNativeRowSwitch {

	static final String ENABLED_PROP = "ghidra.db.nativeDataTypeSignatureRowCodec.enabled";

	/** The three signature-cluster tables and their row path (M2 ruling A2). */
	enum Table {
		FUNCTION_DEFINITIONS(true),
		FUNCTION_PARAMETERS(true),
		CALLING_CONVENTIONS(false);

		private final boolean longKeyRows;

		Table(boolean longKeyRows) {
			this.longKeyRows = longKeyRows;
		}

		/**
		 * True when this table keeps the LS-5a/LS-5b long-key row shape and is
		 * served by the global native-table switches; this signature switch only
		 * classifies it and does not change its storage path (ruling A2).
		 * @return true for the two long-key tables, false for the byte-key table
		 */
		boolean usesLongKeyRows() {
			return longKeyRows;
		}
	}

	private DataTypeSignatureNativeRowSwitch() {
	}

	static boolean isEnabled() {
		return Boolean.parseBoolean(System.getProperty(ENABLED_PROP, "false").trim());
	}

	/**
	 * Classify one of the three exact signature-cluster schemas.
	 * @param schema table schema
	 * @return the table, or null when the switch is off or the schema is not one of the three
	 */
	static Table forSchema(Schema schema) {
		if (!isEnabled() || schema == null) {
			return null;
		}
		if (schema.getKeyFieldType() instanceof LongField) {
			if (isFunctionDefinition(schema)) {
				return Table.FUNCTION_DEFINITIONS;
			}
			if (isFunctionParameter(schema)) {
				return Table.FUNCTION_PARAMETERS;
			}
		}
		else if (schema.getKeyFieldType() instanceof ByteField && isCallingConvention(schema)) {
			return Table.CALLING_CONVENTIONS;
		}
		return null;
	}

	/**
	 * {@code FunctionDefinitionDBAdapterV2.V2_FUN_DEF_SCHEMA}: key "Data Type ID",
	 * 10 columns Name, Comment, Category ID, Return Type ID, Flags, Call Conv ID,
	 * Source Archive ID, Source Data Type ID, Source Sync Time, Last Change Time.
	 */
	private static boolean isFunctionDefinition(Schema schema) {
		Field[] fields = schema.getFields();
		String[] names = schema.getFieldNames();
		return fields.length == 10 && "Data Type ID".equals(schema.getKeyName()) &&
			fields[0] instanceof StringField && fields[1] instanceof StringField &&
			fields[2] instanceof LongField && fields[3] instanceof LongField &&
			fields[4] instanceof ByteField && fields[5] instanceof ByteField &&
			fields[6] instanceof LongField && fields[7] instanceof LongField &&
			fields[8] instanceof LongField && fields[9] instanceof LongField &&
			"Name".equals(names[0]) && "Comment".equals(names[1]) &&
			"Category ID".equals(names[2]) && "Return Type ID".equals(names[3]) &&
			"Flags".equals(names[4]) && "Call Conv ID".equals(names[5]) &&
			"Source Archive ID".equals(names[6]) && "Source Data Type ID".equals(names[7]) &&
			"Source Sync Time".equals(names[8]) && "Last Change Time".equals(names[9]);
	}

	/**
	 * {@code FunctionParameterAdapterV1.V1_PARAMETER_SCHEMA}: key "Parameter ID",
	 * 6 columns Parent ID, Data Type ID, Name, Comment, Ordinal, Data Type Length.
	 */
	private static boolean isFunctionParameter(Schema schema) {
		Field[] fields = schema.getFields();
		String[] names = schema.getFieldNames();
		return fields.length == 6 && "Parameter ID".equals(schema.getKeyName()) &&
			fields[0] instanceof LongField && fields[1] instanceof LongField &&
			fields[2] instanceof StringField && fields[3] instanceof StringField &&
			fields[4] instanceof IntField && fields[5] instanceof IntField &&
			"Parent ID".equals(names[0]) && "Data Type ID".equals(names[1]) &&
			"Name".equals(names[2]) && "Comment".equals(names[3]) &&
			"Ordinal".equals(names[4]) && "Data Type Length".equals(names[5]);
	}

	/**
	 * {@code CallingConventionDBAdapterV0.V0_CALLING_CONVENTION_SCHEMA}: key "ID"
	 * ({@link ByteField}), one column Name.
	 */
	private static boolean isCallingConvention(Schema schema) {
		Field[] fields = schema.getFields();
		String[] names = schema.getFieldNames();
		return fields.length == 1 && "ID".equals(schema.getKeyName()) &&
			fields[0] instanceof StringField && "Name".equals(names[0]);
	}
}
