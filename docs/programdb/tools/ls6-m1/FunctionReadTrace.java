/* ###
 * IP: GHIDRA
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */
// LS-6 M1: deterministic return-sequence trace of the six Function read entry
// points (`program.database.function`, design §3.3 / §4.1 M1-A).
//
// Usage (headless post script, read-only):
//   FunctionReadTrace.java <output-dir>
//
// Writes <output-dir>/<program>.function-trace.txt with:
//   * COUNT      FunctionManager.getFunctionCount()
//   * FULL       FunctionManager.getFunctions(true): one line per function
//   * POINT      per function key: getFunction(key) + getFunctionAt(entry)
//   * THUNKS     per function key: FunctionManagerDB.getThunkFunctionIds(key)
//   * TAGS       per function: Function.getTags() (tag table may be absent)
//   * TAG-TABLE  FunctionTagManager.getAllFunctionTags() (may be empty)
//
// Shape is the LS-8 one (docs/programdb/tools/ls8-m1b/, RelocationReadTrace):
// line 1 is the only leg-specific line (LEG, excluded from the body FNV), the
// TRACE-FNV line is derived and excluded from comparison, and every other line
// must match byte for byte between the Java and the native leg.
//
// Null and empty stay distinct (`null` vs `hex()` with zero bytes; an empty
// name is `name=""`; thunk ids are `ids=null`, `ids=[]` or `ids=[hex,...]`).
// Names/comments are escaped so a changed byte is visible.

import java.io.BufferedWriter;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.Set;

import db.NativeIndexFieldIterator;
import ghidra.app.script.GhidraScript;
import ghidra.program.database.function.FunctionDB;
import ghidra.program.database.function.FunctionManagerDB;
import ghidra.program.model.address.Address;
import ghidra.program.model.listing.Function;
import ghidra.program.model.listing.FunctionIterator;
import ghidra.program.model.listing.FunctionManager;
import ghidra.program.model.listing.FunctionTag;
import ghidra.program.model.listing.FunctionTagManager;

public class FunctionReadTrace extends GhidraScript {

	private static final long FNV_OFFSET = 0xcbf29ce484222325L;
	private static final long FNV_PRIME = 0x100000001b3L;

	private long traceFnv = FNV_OFFSET;
	private BufferedWriter out;

	@Override
	public void run() throws Exception {
		String[] args = getScriptArgs();
		if (args.length != 1) {
			throw new IllegalArgumentException("usage: FunctionReadTrace.java <output-dir>");
		}
		Path outDir = Paths.get(args[0]).toAbsolutePath();
		Files.createDirectories(outDir);
		Path outFile = outDir.resolve(safeName(currentProgram.getName()) + ".function-trace.txt");

		try (BufferedWriter writer = Files.newBufferedWriter(outFile, StandardCharsets.UTF_8)) {
			out = writer;
			write("LEG requested nativeBufferMgr=" + property("ghidra.db.nativeBufferMgr.enabled") +
				" nativeManaged=" + property("ghidra.db.nativeManaged.enabled") +
				" nativeTable=" + property("ghidra.db.nativeTable.enabled") +
				" nativeL2IndexRow=" + property("ghidra.db.nativeL2IndexRow.enabled") +
				" nativeFunctionRowCodec=" +
				property("ghidra.db.nativeFunctionRowCodec.enabled"));
			write("PROGRAM name=" + currentProgram.getName() + " language=" +
				currentProgram.getLanguageID() + " imageBase=" + currentProgram.getImageBase());

			FunctionManager manager = currentProgram.getFunctionManager();
			FunctionTagManager tagManager = manager.getFunctionTagManager();
			int count = manager.getFunctionCount();
			List<Function> all = collect(manager.getFunctions(true));
			write("COUNT n=" + count + " iterated=" + all.size());
			if (count <= 0 || all.isEmpty()) {
				write("RESULT: FAIL reason=no-functions");
				return;
			}
			for (Function function : all) {
				if (!(function instanceof FunctionDB)) {
					write("RESULT: FAIL reason=unsupported-function");
					return;
				}
			}

			writeRows("FULL", all);

			long pointFnv = FNV_OFFSET;
			int points = 0;
			for (Function function : all) {
				long key = keyOf(function);
				Function byKey = manager.getFunction(key);
				Address entry = function.getEntryPoint();
				Function byEntry = manager.getFunctionAt(entry);
				String line = String.format("key=%016x", key) + " row=" + rowText(byKey) +
					" at=" + keyText(byEntry);
				write("POINT " + line);
				pointFnv = fnvString(pointFnv, line);
				points++;
			}
			write("POINT-END count=" + points + " fnv=" + String.format("%016x", pointFnv));

			if (!(manager instanceof FunctionManagerDB)) {
				write("RESULT: FAIL reason=unsupported-manager");
				return;
			}
			FunctionManagerDB managerDB = (FunctionManagerDB) manager;

			// §3.3 row 4: thunk reverse lookup, indexIterator(LINKED_FUNCTION_ID_COL,...).
			long thunkFnv = FNV_OFFSET;
			int thunkRows = 0;
			for (Function function : all) {
				long key = keyOf(function);
				// getThunkFunctionIds is documented to return null when no thunk references
				// the function. null and an empty list are different answers, so they are
				// recorded as "ids=null" and "ids=[]" and never folded together.
				List<Long> returned = managerDB.getThunkFunctionIds(key);
				List<Long> ids = returned == null ? null : new ArrayList<>(returned);
				if (ids != null) {
					ids.sort(Comparator.naturalOrder());
				}
				String line = String.format("key=%016x", key) +
					" n=" + (ids == null ? 0 : ids.size()) + " ids=" + idsHash(ids);
				write("THUNKS " + line);
				thunkFnv = fnvString(thunkFnv, line);
				thunkRows++;
			}
			write("THUNKS-END count=" + thunkRows + " fnv=" + String.format("%016x", thunkFnv));

			// §3.3 row 5: tag mapping per function, indexIterator(V0_FUNCTION_ID_COL,...).
			long tagFnv = FNV_OFFSET;
			int tagRows = 0;
			for (Function function : all) {
				long key = keyOf(function);
				Set<FunctionTag> tags = function.getTags();
				List<FunctionTag> sorted = new ArrayList<>(tags);
				sorted.sort(Comparator.comparingLong(FunctionTag::getId));
				String line = String.format("key=%016x", key) + " n=" + sorted.size() +
					" tags=" + tagsHash(sorted);
				write("TAGS " + line);
				tagFnv = fnvString(tagFnv, line);
				tagRows++;
			}
			write("TAGS-END count=" + tagRows + " fnv=" + String.format("%016x", tagFnv));

			// §3.3 row 6: whole tag table (table==null -> EmptyRecordIterator).
			List<FunctionTag> allTags = new ArrayList<>(tagManager.getAllFunctionTags());
			allTags.sort(Comparator.comparingLong(FunctionTag::getId));
			long tableFnv = FNV_OFFSET;
			int index = 0;
			for (FunctionTag tag : allTags) {
				String line = "id=" + String.format("%016x", tag.getId()) +
					" name=" + escape(tag.getName()) + " comment=" + escape(tag.getComment());
				write("TAG-TABLE " + index + " " + line);
				tableFnv = fnvString(tableFnv, line);
				index++;
			}
			write("TAG-TABLE-END count=" + allTags.size() + " fnv=" +
				String.format("%016x", tableFnv));

			write("TRACE-FNV " + String.format("%016x", traceFnv));
			write("RESULT: PASS count=" + count + " full=" + all.size() + " points=" + points +
				" thunks=" + thunkRows + " tags=" + tagRows + " tagtable=" + allTags.size());
		}
		finally {
			out = null;
		}

		// Additional invariant `fallbackWarnings=0` (design 4.2): the read entries above are
		// what drive the index iterators, so the counters have to be sampled in this same JVM,
		// after they ran. Printed to the log, NOT written into the trace: the trace text, the
		// comparison and the exit criteria stay exactly as they were. `servedRows=0` means this
		// pass did not drive the native index iterator at all, i.e. the reading proves nothing
		// about fallback on the path it never took.
		println("COUNTERS fallbackWarnings=" + NativeIndexFieldIterator.fallbackWarnings() +
			" servedRows=" + NativeIndexFieldIterator.servedRows() +
			" pointQueries=" + NativeIndexFieldIterator.pointQueries() +
			" maintenanceWrites=" + NativeIndexFieldIterator.maintenanceWrites() +
			" unsupportedIterators=" + NativeIndexFieldIterator.unsupportedIterators() +
			" source=NativeIndexFieldIterator(global,not-domain-attributed)");
	}

	private static String property(String name) {
		return Boolean.toString(Boolean.parseBoolean(System.getProperty(name, "false").trim()));
	}

	private static String safeName(String name) {
		return name.replaceAll("[^A-Za-z0-9._-]", "_");
	}

	private void write(String line) throws Exception {
		out.write(line);
		out.write('\n');
		// LEG records the switch set, the one line the legs are allowed to differ in;
		// leaving it out lets both legs print the same TRACE-FNV.
		if (line.startsWith("RESULT") || line.startsWith("TRACE-FNV") || line.startsWith("LEG")) {
			return;
		}
		traceFnv = fnvString(traceFnv, line);
	}

	private void writeRows(String section, List<Function> rows) throws Exception {
		long sectionFnv = FNV_OFFSET;
		int index = 0;
		for (Function function : rows) {
			String line = serialize(function);
			write(section + " " + index + " " + line);
			sectionFnv = fnvString(sectionFnv, line);
			index++;
		}
		write(section + "-END count=" + rows.size() + " fnv=" +
			String.format("%016x", sectionFnv));
	}

	private static List<Function> collect(FunctionIterator iterator) {
		List<Function> rows = new ArrayList<>();
		while (iterator.hasNext()) {
			rows.add(iterator.next());
		}
		return rows;
	}

	private static String rowText(Function function) {
		return function == null ? "missing"
				: String.format("%016x", fnvString(FNV_OFFSET, serialize(function)));
	}

	private static String keyText(Function function) {
		return function == null ? "null" : String.format("%016x", keyOf(function));
	}

	private static long keyOf(Function function) {
		return ((FunctionDB) function).getID();
	}

	private static String idsHash(List<Long> ids) {
		if (ids == null) {
			return "null";
		}
		StringBuilder text = new StringBuilder("[");
		for (int i = 0; i < ids.size(); i++) {
			if (i > 0) {
				text.append(',');
			}
			text.append(String.format("%016x", ids.get(i)));
		}
		return text.append(']').toString();
	}

	private static String tagsHash(List<FunctionTag> tags) {
		if (tags.isEmpty()) {
			return "empty";
		}
		StringBuilder text = new StringBuilder();
		for (int i = 0; i < tags.size(); i++) {
			FunctionTag tag = tags.get(i);
			if (i > 0) {
				text.append('\n');
			}
			text.append(String.format("%016x", tag.getId()))
				.append(':').append(tag.getName())
				.append(':').append(tag.getComment());
		}
		return String.format("%016x", fnvString(FNV_OFFSET, text.toString()));
	}

	/** Canonical row text: every field the six entries can observe. */
	private static String serialize(Function function) {
		StringBuilder line = new StringBuilder();
		line.append("key=").append(String.format("%016x", keyOf(function)));
		line.append(" entry=").append(addressText(function.getEntryPoint()));
		line.append(" name=").append(escape(function.getName()));
		line.append(" thunk=").append(function.isThunk());
		line.append(" thunked=").append(keyText(function.getThunkedFunction(false)));
		return line.toString();
	}

	private static String addressText(Address address) {
		return address == null ? "null" : address.toString();
	}

	private static String escape(String value) {
		if (value == null) {
			return "null";
		}
		StringBuilder escaped = new StringBuilder("\"");
		for (int i = 0; i < value.length(); i++) {
			char c = value.charAt(i);
			switch (c) {
				case '\\' -> escaped.append("\\\\");
				case '"' -> escaped.append("\\\"");
				case '\n' -> escaped.append("\\n");
				case '\r' -> escaped.append("\\r");
				case '\t' -> escaped.append("\\t");
				default -> {
					if (c < 0x20 || c > 0x7e) {
						escaped.append(String.format("\\u%04x", (int) c));
					}
					else {
						escaped.append(c);
					}
				}
			}
		}
		return escaped.append('"').toString();
	}

	private static long fnvString(long state, String text) {
		for (byte value : text.getBytes(StandardCharsets.UTF_8)) {
			state ^= value & 0xffL;
			state *= FNV_PRIME;
		}
		state ^= '\n';
		state *= FNV_PRIME;
		return state;
	}
}
