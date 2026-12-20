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
// Reports the row counts and table roots of the two memory row tables, plus the
// one invariant `MemoryMapDBAdapterV3Base.getSubBlockMap()` relies on: every
// `Memory Blocks` key must have at least one `Sub Memory Blocks` row.
//
// This is the reopen probe for the structure-root write-back. Running it after an
// import records the counts the import produced; running it on `-process
// -noanalysis -readOnly` records what a reopen sees. Reaching the end of the
// script at all means the program opened, which is the first half of the gate.
//
// Read-only. The tables live on the program's DBHandle; `getDBHandle` is not on
// the Program interface, so it is reached by reflection (the TableReport
// precedent) instead of widening a product API for an observer.

import java.lang.reflect.Method;
import java.util.HashSet;
import java.util.Set;

import db.DBHandle;
import db.DBRecord;
import db.RecordIterator;
import db.Table;
import ghidra.app.script.GhidraScript;

public class MemRowCounts extends GhidraScript {

	private static final String BLOCKS = "Memory Blocks";
	private static final String SUBS = "Sub Memory Blocks";

	@Override
	public void run() throws Exception {
		Method getDbh = currentProgram.getClass().getMethod("getDBHandle");
		DBHandle dbh = (DBHandle) getDbh.invoke(currentProgram);
		Table blocks = dbh.getTable(BLOCKS);
		Table subs = dbh.getTable(SUBS);
		if (blocks == null || subs == null) {
			throw new IllegalStateException(
				"MEMROW-FAIL: the program has no " + BLOCKS + "/" + SUBS + " table");
		}

		Set<Long> parents = new HashSet<>();
		long subRows = 0;
		RecordIterator subIt = subs.iterator();
		while (subIt.hasNext()) {
			DBRecord record = subIt.next();
			parents.add(record.getLongValue(0));
			subRows++;
		}

		long blockRows = 0;
		long orphanBlocks = 0;
		RecordIterator blockIt = blocks.iterator();
		while (blockIt.hasNext()) {
			DBRecord record = blockIt.next();
			blockRows++;
			if (!parents.contains(record.getKey())) {
				orphanBlocks++;
			}
		}

		println("MEMROW blocks=" + blockRows + " subs=" + subRows + " parentKeys=" + parents.size() +
			" orphanBlocks=" + orphanBlocks + " blocksRoot=" +
			blocks.getRootBufferIdForNative() + " subsRoot=" +
			subs.getRootBufferIdForNative());

		if (orphanBlocks != 0) {
			throw new IllegalStateException("MEMROW-FAIL: " + orphanBlocks + " of " + blockRows +
				" block row(s) have no sub-block row; that is the shape that makes " +
				"MemoryBlockDBBase.refresh sort a null list");
		}
	}
}
