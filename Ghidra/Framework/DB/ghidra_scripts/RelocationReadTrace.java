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
// LS-8 M1: deterministic return-sequence trace of the five relocation read
// entry points (`program.database.reloc`, design §1.2 / §4.1 M1).
//
// Usage (headless post script, read-only):
//   RelocationReadTrace.java <output-dir>
//
// Writes <output-dir>/<program>.reloc-trace.txt with, in address order:
//   * SIZE            RelocationTable.getSize()
//   * FULL            RelocationTable.getRelocations(): one line per row
//                     (address, status, type, values, bytes, symbol name)
//   * SET-FULL        getRelocations(currentProgram.getMemory())
//   * SET-HALF        getRelocations(first half of the address space)
//   * POINT           per distinct address: getRelocations(addr),
//                     hasRelocation(addr), getRelocationAddressAfter(addr)
//   * AFTER-BEFORE    getRelocationAddressAfter(program.getMinAddress())
//
// The same script runs in both legs of the M1 pair (all native switches off /
// on). Line 1 is the only leg-specific line, so every other line must match
// byte for byte; the last line pins the FNV-1a 64 of the body for a cheap gate.
// The LEG line is excluded from that FNV, so both legs print the same value.
//
// Null and empty are distinct (`null` vs `hex=` with zero bytes; an empty
// symbol is `symbol=""`). Binary values are lower-case hex; symbol names are
// escaped so a changed byte is always visible.

import java.io.BufferedWriter;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.Iterator;
import java.util.List;

import ghidra.app.script.GhidraScript;
import ghidra.program.model.address.Address;
import ghidra.program.model.address.AddressSet;
import ghidra.program.model.address.AddressSetView;
import ghidra.program.model.reloc.Relocation;
import ghidra.program.model.reloc.RelocationTable;

public class RelocationReadTrace extends GhidraScript {

	private static final long FNV_OFFSET = 0xcbf29ce484222325L;
	private static final long FNV_PRIME = 0x100000001b3L;

	private long traceFnv = FNV_OFFSET;
	private BufferedWriter out;

	@Override
	public void run() throws Exception {
		String[] args = getScriptArgs();
		if (args.length != 1) {
			throw new IllegalArgumentException("usage: RelocationReadTrace.java <output-dir>");
		}
		Path outDir = Paths.get(args[0]).toAbsolutePath();
		Files.createDirectories(outDir);
		Path outFile = outDir.resolve(safeName(currentProgram.getName()) + ".reloc-trace.txt");

		try (BufferedWriter writer = Files.newBufferedWriter(outFile, StandardCharsets.UTF_8)) {
			out = writer;
			write("LEG requested nativeBufferMgr=" + property("ghidra.db.nativeBufferMgr.enabled") +
				" nativeManaged=" + property("ghidra.db.nativeManaged.enabled") +
				" nativeTable=" + property("ghidra.db.nativeTable.enabled") +
				" nativeL2IndexRow=" + property("ghidra.db.nativeL2IndexRow.enabled") +
				" nativeRelocationRowCodec=" +
				property("ghidra.db.nativeRelocationRowCodec.enabled"));
			write("PROGRAM name=" + currentProgram.getName() + " language=" +
				currentProgram.getLanguageID() + " imageBase=" + currentProgram.getImageBase());

			RelocationTable table = currentProgram.getRelocationTable();
			write("SIZE n=" + table.getSize());
			if (table.getSize() <= 0) {
				write("RESULT: FAIL reason=no-relocations");
				return;
			}

			List<Relocation> all = collect(table.getRelocations());
			writeRows("FULL", all);

			AddressSetView memory = currentProgram.getMemory();
			List<Relocation> memoryRows = collect(table.getRelocations(memory));
			writeRows("SET-FULL", memoryRows);

			Address half = all.get(all.size() / 2).getAddress();
			Address low = currentProgram.getMinAddress();
			AddressSet halfSet = low == null ? new AddressSet() : new AddressSet(low, half);
			List<Relocation> halfRows = collect(table.getRelocations(halfSet));
			writeRows("SET-HALF", halfRows);

			List<Address> distinct = distinctAddresses(all);
			long pointFnv = FNV_OFFSET;
			for (Address address : distinct) {
				List<Relocation> at = table.getRelocations(address);
				boolean has = table.hasRelocation(address);
				Address after = table.getRelocationAddressAfter(address);
				String line = addressText(address) + " n=" + at.size() + " has=" + has +
					" rows=" + String.format("%016x", hashRows(at)) + " after=" +
					addressText(after);
				write("POINT " + line);
				pointFnv = fnvString(pointFnv, line);
			}
			write("POINT-COUNT n=" + distinct.size() + " fnv=" + String.format("%016x", pointFnv));

			Address before = table.getRelocationAddressAfter(currentProgram.getMinAddress());
			write("AFTER-BEFORE from=" + addressText(currentProgram.getMinAddress()) + " to=" +
				addressText(before));

			write("TRACE-FNV " + String.format("%016x", traceFnv));
			write("RESULT: PASS size=" + table.getSize() + " full=" + all.size() +
				" setfull=" + memoryRows.size() + " sethalf=" + halfRows.size() +
				" points=" + distinct.size());
		}
		finally {
			out = null;
		}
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
		// LEG records the switch set, the one line the legs are allowed to differ in; leaving it
		// out lets both legs print the same TRACE-FNV, which the body comparison can then use.
		if (line.startsWith("RESULT") || line.startsWith("TRACE-FNV") || line.startsWith("LEG")) {
			return;
		}
		traceFnv = fnvString(traceFnv, line);
	}

	private void writeRows(String section, List<Relocation> rows) throws Exception {
		long sectionFnv = FNV_OFFSET;
		int index = 0;
		for (Relocation relocation : rows) {
			String line = serialize(relocation);
			write(section + " " + index + " " + line);
			sectionFnv = fnvString(sectionFnv, line);
			index++;
		}
		write(section + "-END count=" + rows.size() + " fnv=" +
			String.format("%016x", sectionFnv));
	}

	private static List<Relocation> collect(Iterator<Relocation> iterator) {
		List<Relocation> rows = new ArrayList<>();
		while (iterator.hasNext()) {
			rows.add(iterator.next());
		}
		return rows;
	}

	private static List<Address> distinctAddresses(List<Relocation> rows) {
		List<Address> addresses = new ArrayList<>();
		Address previous = null;
		for (Relocation relocation : rows) {
			Address address = relocation.getAddress();
			if (previous == null || !previous.equals(address)) {
				addresses.add(address);
				previous = address;
			}
		}
		return addresses;
	}

	private static long hashRows(List<Relocation> rows) {
		long state = FNV_OFFSET;
		for (Relocation relocation : rows) {
			state = fnvString(state, serialize(relocation));
		}
		return state;
	}

	/** Canonical row text: every field the five entries can observe. */
	private static String serialize(Relocation relocation) {
		StringBuilder line = new StringBuilder();
		line.append("addr=").append(addressText(relocation.getAddress()));
		line.append(" status=").append(relocation.getStatus().name());
		line.append(" type=").append(relocation.getType());
		long[] values = relocation.getValues();
		line.append(" values=");
		if (values == null) {
			line.append("null");
		}
		else if (values.length == 0) {
			line.append("empty");
		}
		else {
			for (int i = 0; i < values.length; i++) {
				if (i > 0) {
					line.append(',');
				}
				line.append(values[i]);
			}
		}
		byte[] bytes = relocation.getBytes();
		line.append(" bytes=");
		if (bytes == null) {
			line.append("null");
		}
		else {
			line.append("hex(").append(bytes.length).append(")=");
			for (byte value : bytes) {
				line.append(String.format("%02x", value & 0xff));
			}
		}
		line.append(" length=").append(relocation.getLength());
		line.append(" symbol=").append(escape(relocation.getSymbolName()));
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
