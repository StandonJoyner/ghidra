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
// LS-6 M1 additional invariants (design section 4.2, last paragraph):
//
//   "fallbackWarnings=0; Thunk Functions#0 and Function Tag Map#0 index rows ==
//    main rows; Function Data / Thunk Functions keys do NOT contain record
//    numbers newly allocated by the kernel (K1, section 1.2)."
//
// This probe covers the two that need code: the global fallback warning counter
// and K1. The index-vs-main row counts come from TableDigest / TableRawDigest in
// the runner.
//
// K1 (section 1.2: the function row key IS the function's symbol id) is checked
// by reading the RAW record keys out of the two tables and asking, for every key:
//   * does a function exist for that key (otherwise the key is allocated by the
//     table, which is exactly what K1 forbids),
//   * does a symbol with that id exist (the key lives in symbol space, not in a
//     dense record-number space),
//   * is that symbol the function's own symbol (key == function.getSymbol().getID()).
//
// Read only. No product code, no switch default, no writes.
//
// Prints:
//   COUNTERS fallbackWarnings=... servedRows=... pointQueries=... maintenanceWrites=... unsupportedIterators=... source=...
//   K1 table=Function_Data rows=... withSymbol=... withoutFunction=... withoutSymbol=... symbolMismatch=... hits=...
//   K1 table=Thunk_Functions rows=... ...
//   RESULT: PASS|FAIL ...

import java.util.HashSet;
import java.util.Set;

import db.DBHandle;
import db.DBRecord;
import db.RecordIterator;
import db.Table;
import db.NativeIndexFieldIterator;
import ghidra.app.script.GhidraScript;
import ghidra.program.database.ProgramDB;
import ghidra.program.model.listing.Function;
import ghidra.program.model.symbol.Symbol;
import ghidra.program.model.symbol.SymbolIterator;

public class FunctionInvariantProbe extends GhidraScript {

	private static final String[] TABLES = { "Function Data", "Thunk Functions" };

	@Override
	public void run() throws Exception {
		Set<Long> symbolIds = new HashSet<>();
		SymbolIterator symbols = currentProgram.getSymbolTable().getAllSymbols(true);
		while (symbols.hasNext()) {
			Symbol symbol = symbols.next();
			symbolIds.add(symbol.getID());
		}

		println("COUNTERS fallbackWarnings=" + NativeIndexFieldIterator.fallbackWarnings() +
			" servedRows=" + NativeIndexFieldIterator.servedRows() +
			" pointQueries=" + NativeIndexFieldIterator.pointQueries() +
			" maintenanceWrites=" + NativeIndexFieldIterator.maintenanceWrites() +
			" unsupportedIterators=" + NativeIndexFieldIterator.unsupportedIterators() +
			" source=NativeIndexFieldIterator(global,not-domain-attributed)");

		long totalHits = 0;
		// Program (the currentProgram field type) has no getDBHandle; ProgramDB does.
		DBHandle handle = ((ProgramDB) currentProgram).getDBHandle();
		for (String name : TABLES) {
			Table table = handle.getTable(name);
			if (table == null) {
				println("K1 table=" + token(name) + " rows=0 absent=1 hits=0");
				continue;
			}
			long rows = 0;
			long withSymbol = 0;
			long withoutFunction = 0;
			long withoutSymbol = 0;
			long symbolMismatch = 0;
			long firstKey = -1;
			long lastKey = -1;
			RecordIterator records = table.iterator();
			while (records.hasNext()) {
				DBRecord record = records.next();
				long key = record.getKey();
				if (firstKey < 0) {
					firstKey = key;
				}
				lastKey = key;
				rows++;
				Function function = currentProgram.getFunctionManager().getFunction(key);
				if (function == null) {
					withoutFunction++;
				}
				else if (function.getSymbol().getID() != key) {
					symbolMismatch++;
				}
				if (symbolIds.contains(key)) {
					withSymbol++;
				}
				else {
					withoutSymbol++;
				}
			}
			long hits = withoutFunction + withoutSymbol + symbolMismatch;
			totalHits += hits;
			println("K1 table=" + token(name) + " rows=" + rows + " withSymbol=" + withSymbol +
				" withoutFunction=" + withoutFunction + " withoutSymbol=" + withoutSymbol +
				" symbolMismatch=" + symbolMismatch + " hits=" + hits +
				" firstKey=" + hex(firstKey) + " lastKey=" + hex(lastKey));
		}

		println("RESULT: " + (totalHits == 0 ? "PASS" : "FAIL") + " k1Hits=" + totalHits +
			" fallbackWarnings=" + NativeIndexFieldIterator.fallbackWarnings());
	}

	private static String token(String tableName) {
		return tableName.replaceAll("[^A-Za-z0-9#]", "_");
	}

	private static String hex(long value) {
		return value < 0 ? "-" : String.format("%016x", value);
	}
}
