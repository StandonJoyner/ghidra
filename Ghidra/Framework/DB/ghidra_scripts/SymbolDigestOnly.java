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
// Row digests of the symbol tables, without touching the program (comparison aid).
// Used to read a database written by one storage engine through the other engine.
//@category Storage
import ghidra.app.script.GhidraScript;

import java.util.ArrayList;
import java.util.List;

import db.DBHandle;
import db.DBRecord;
import db.RecordIterator;
import db.Table;

public class SymbolDigestOnly extends GhidraScript {

	@Override
	public void run() throws Exception {
		Object handle = currentProgram.getClass().getMethod("getDBHandle").invoke(currentProgram);
		for (String name : new String[] { "Symbols", "Label History" }) {
			dump((DBHandle) handle, name);
		}
	}

	private void dump(DBHandle handle, String name) throws Exception {
		Table table = handle.getTable(name);
		if (table == null) {
			println("DIGEST " + name + " missing");
			return;
		}
		int columns = name.equals("Label History") ? 3 : table.getSchema().getFieldCount();
		List<String> rows = new ArrayList<>();
		RecordIterator it = table.iterator();
		while (it.hasNext()) {
			DBRecord rec = it.next();
			StringBuilder sb = new StringBuilder();
			sb.append(rec.getKey()).append('\t');
			for (int i = 0; i < columns; i++) {
				sb.append(hex(rec.getBinaryData(i))).append('|');
			}
			rows.add(sb.toString());
		}
		println("DIGEST " + name + " rows=" + rows.size() + " fnv=" + fnv(rows));
	}

	private static String hex(byte[] b) {
		if (b == null) {
			return "null";
		}
		StringBuilder sb = new StringBuilder();
		for (byte x : b) {
			sb.append(String.format("%02x", x));
		}
		return sb.toString();
	}

	private static String fnv(List<String> rows) {
		long h = 0xcbf29ce484222325L;
		for (String row : rows) {
			for (byte b : row.getBytes(java.nio.charset.StandardCharsets.UTF_8)) {
				h ^= (b & 0xff);
				h *= 0x100000001b3L;
			}
			h ^= 0x0a;
			h *= 0x100000001b3L;
		}
		return String.format("%016x", h);
	}
}