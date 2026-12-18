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

import org.junit.After;
import org.junit.Before;
import org.junit.Test;

import com.google.common.collect.Sets;

import generic.test.AbstractGenericTest;
import ghidra.program.model.data.*;

/**
 * R3 regression: undo/redo must not leave a secondary-index point-query handle
 * cached on a root that the undo released.
 * <p>
 * The sequence is deliberately strict: delete components, commit the whole
 * transaction, undo, <b>redo without any read in between</b>, then start a new
 * transaction and read. A read between undo and redo marks the detached union
 * record deleted, after which the stale in-memory component list is served
 * without touching the index — that "intermediate read" variant is a false pass
 * and is not used here.
 * <p>
 * With only {@code ghidra.db.nativeBufferMgr.enabled=true} this failed before
 * the fix: the native undo dropped the table's root buffer id, redo restored the
 * id but not the kernel table handle cached inside {@code FieldIndexTable}, and
 * the component point query silently returned zero rows (Length stayed 2
 * because it comes from the union record, not the index). The pure Java leg
 * never opens that handle and stays green.
 */
public class UnionDBIndexHandleUndoRedoTest extends AbstractGenericTest {

	private TransientDataTypeManager dtm;
	private UnionDB union;
	private int txId;

	@Before
	public void setUp() throws Exception {
		dtm = new TransientDataTypeManager("dummyDTM");
		txId = dtm.startTransaction("Test");
		union = (UnionDB) dtm.addDataType(new UnionDataType("TestUnion"),
			DataTypeConflictHandler.DEFAULT_HANDLER);
		union.add(new ByteDataType(), "field1", "Comment1");
		union.add(new WordDataType(), null, "Comment2");
		union.add(new DWordDataType(), "field3", null);
		union.add(new ByteDataType(), "field4", "Comment4");
	}

	@After
	public void tearDown() {
		if (dtm != null) {
			dtm.endTransaction(txId, true);
			dtm.close();
		}
	}

	@Test
	public void testComponentIndexAfterUndoRedoWithoutIntermediateRead() throws Exception {
		Structure struct = (Structure) dtm.addDataType(new StructureDataType("struct_1", 0),
			DataTypeConflictHandler.DEFAULT_HANDLER);
		struct.add(new ByteDataType());
		struct.add(new StringDataType(), 10);
		union.add(struct);
		assertEquals(5, union.getNumComponents());

		union.delete(Sets.newHashSet(2, 4));
		assertEquals(3, union.getNumComponents());

		// Commit the entire setup transaction, then undo and redo it. Nothing reads
		// the union between undo and redo on purpose (see class javadoc).
		dtm.endTransaction(txId, true);
		assertTrue(dtm.getDataStore().canUndo());
		dtm.getDataStore().undo();
		assertTrue(dtm.getDataStore().canRedo());
		dtm.getDataStore().redo();
		txId = dtm.startTransaction("Continue Test");

		// Length comes from the union record (primary table); components come from
		// the ParentId secondary index (a native point query under native BufferMgr).
		assertEquals(2, union.getLength());
		assertEquals(3, union.getNumComponents());
		DataTypeComponent[] comps = union.getDefinedComponents();
		assertEquals(3, comps.length);
		assertEquals("field1", comps[0].getFieldName());
		assertEquals("Comment2", comps[1].getComment());
		assertEquals("field4", comps[2].getFieldName());
		assertEquals(2, comps[2].getOrdinal());
	}
}
