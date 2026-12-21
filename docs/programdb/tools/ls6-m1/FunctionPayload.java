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
// LS-6 M1 construction load (design section 2.2, criterion 5).
//
// Both corpora have `Function Tags` / `Function Tag Map` ABSENT and
// `Thunk Functions` with zero rows, so absent/empty only proves "not present".
// Row equivalence for those tables has to be carried by a constructed payload:
// this script builds one through the PUBLIC API only and writes a manifest that
// says exactly what it built.
//
// What it builds (deterministic, marker visible in the data itself):
//   * two function tags whose names and comments carry LS6M1-CONSTRUCTED,
//   * tag mappings on the first few non-external functions (address order),
//   * one thunk relation: the second non-external function becomes a thunk of
//     the first one, via Function.setThunkedFunction -> ThunkFunctions table,
//     which is what gives `Thunk Functions#0` its first non-zero row.
//
// It writes nothing else, changes no product code and no switch default.
//
// Writes <output-dir>/<program>.payload-manifest.txt:
//   PAYLOAD tag=... id=... comment=...
//   PAYLOAD mapping func=<hex> tag=...
//   PAYLOAD thunk func=<hex> target=<hex>
//   PAYLOAD COUNT tags=.. mappings=.. thunks=..
//   RESULT: PASS ...

import java.io.BufferedWriter;
import java.io.File;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.List;

import ghidra.app.script.GhidraScript;
import ghidra.program.model.listing.Function;
import ghidra.program.model.listing.FunctionTag;
import ghidra.program.model.listing.FunctionTagManager;

public class FunctionPayload extends GhidraScript {

	private static final String TAG_A = "LS6M1-CONSTRUCTED-TAG-A";
	private static final String TAG_B = "LS6M1-CONSTRUCTED-TAG-B";
	private static final String MARKER =
		"constructed payload for LS-6 M1 evidence (LS6M1-CONSTRUCTED); not corpus data";

	private BufferedWriter out;

	@Override
	public void run() throws Exception {
		String[] args = getScriptArgs();
		if (args.length != 1) {
			printerr("usage: FunctionPayload.java <output-dir>");
			return;
		}
		Path dir = Paths.get(args[0]);
		Files.createDirectories(dir);
		Path manifestPath = dir.resolve(sanitize(currentProgram.getName()) + ".payload-manifest.txt");

		FunctionTagManager tagManager = currentProgram.getFunctionManager().getFunctionTagManager();
		List<Function> targets = nonExternal(4);
		if (targets.size() < 3) {
			printerr("need at least three non-external functions, found " + targets.size());
			return;
		}

		List<String> lines = new ArrayList<>();
		int transaction = currentProgram.startTransaction("ls6-m1-constructed-payload");
		boolean committed = false;
		try {
			FunctionTag a = tagManager.createFunctionTag(TAG_A, MARKER);
			FunctionTag b = tagManager.createFunctionTag(TAG_B, MARKER);
			lines.add("PAYLOAD tag=" + a.getName() + " id=" + a.getId() + " comment=" + MARKER);
			lines.add("PAYLOAD tag=" + b.getName() + " id=" + b.getId() + " comment=" + MARKER);

			int mappings = 0;
			for (int i = 0; i < targets.size() - 1; i++) {
				Function function = targets.get(i);
				String tag = (i < 2) ? TAG_A : TAG_B;
				if (function.addTag(tag)) {
					mappings++;
					lines.add("PAYLOAD mapping func=" + hex(function.getEntryPoint().getOffset()) +
						" tag=" + tag);
				}
			}

			// thunk positive example: targets[1] becomes a thunk of targets[0]
			Function thunk = targets.get(1);
			Function target = targets.get(0);
			thunk.setThunkedFunction(target);
			lines.add("PAYLOAD thunk func=" + hex(thunk.getEntryPoint().getOffset()) + " target=" +
				hex(target.getEntryPoint().getOffset()));

			lines.add("PAYLOAD COUNT tags=2 mappings=" + mappings + " thunks=1");
			currentProgram.endTransaction(transaction, true);
			committed = true;
		}
		finally {
			if (!committed) {
				currentProgram.endTransaction(transaction, false);
			}
		}

		// No explicit program.save here: headless keeps a transaction/lock around script
		// execution ("Unable to lock due to active transaction"), and it saves the program
		// when the -process pass ends. The runner then reopens read-only, so the legs do
		// read back persisted data.

		out = Files.newBufferedWriter(manifestPath, StandardCharsets.UTF_8);
		try {
			for (String line : lines) {
				out.write(line);
				out.write('\n');
			}
			out.write("RESULT: PASS manifest=" + manifestPath.getFileName() + "\n");
		}
		finally {
			out.close();
		}
		println("FunctionPayload> " + manifestPath);
	}

	private List<Function> nonExternal(int limit) {
		List<Function> picked = new ArrayList<>();
		for (Function function : currentProgram.getFunctionManager().getFunctions(true)) {
			if (function.isExternal()) {
				continue;
			}
			picked.add(function);
			if (picked.size() == limit) {
				break;
			}
		}
		return picked;
	}

	private static String hex(long value) {
		return String.format("%016x", value);
	}

	private static String sanitize(String name) {
		return name.replaceAll("[^A-Za-z0-9._-]", "_");
	}
}
