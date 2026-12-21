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
// LS-8 M2: deterministic constructed relocation payload (design §4.1 M2).
//
// Usage (headless post script, writable program, saves on exit):
//   RelocationWritePayload.java <output-dir>
//
// The matrix is status 0..6 x Bytes (null via the byteLength overload / four
// explicit bytes) x Values (null / 1 element / 3 elements), plus three rows at
// one address to cover "same address, multiple rows". Addresses come from the
// program's existing relocations so the null-Bytes rows can read their original
// bytes from memory; both legs run this on byte-identical copies of the same
// project, so key allocation and row order are identical.
//
// Writes <output-dir>/<program>.reloc-payload.txt:
//   * LEG / PROGRAM   leg label and program identity
//   * POOL            address pool size and the row count before the writes
//   * PAYLOAD <i>     one line per added row, every field the read entries see
//   * PAYLOAD-END     count + FNV-1a 64 over the row lines
//   * PAYLOAD-SIZE    table size after the writes
//   * RESULT          PASS/added=<n> or FAIL
//
// The row text is the same canonical form as RelocationReadTrace, so the two
// files can be diffed field by field.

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
import ghidra.program.model.address.AddressFactory;
import ghidra.program.model.reloc.Relocation;
import ghidra.program.model.reloc.Relocation.Status;
import ghidra.program.model.reloc.RelocationTable;

public class RelocationWritePayload extends GhidraScript {

	private static final long FNV_OFFSET = 0xcbf29ce484222325L;
	private static final long FNV_PRIME = 0x100000001b3L;

	/** Values dimension: null, one element, three elements. */
	private static final long[][] VALUES =
		{ null, new long[] { 0x11L }, new long[] { 0x11L, 0x22L, 0x33L } };
	/** Bytes dimension: the four explicit bytes; the null form uses byteLength. */
	private static final byte[] BYTES = { (byte) 0xde, (byte) 0xad, (byte) 0xbe, (byte) 0xef };
	private static final String[] SYMBOLS = { null, "", "ls8-m2", "\u7b26\u53f7" };
	private static final int BYTE_LENGTH = 4;
	private static final int ADDRESS_POOL = 64;

	private BufferedWriter out;

	@Override
	public void run() throws Exception {
		String[] args = getScriptArgs();
		if (args.length != 1) {
			throw new IllegalArgumentException("usage: RelocationWritePayload.java <output-dir>");
		}
		Path outDir = Paths.get(args[0]).toAbsolutePath();
		Files.createDirectories(outDir);
		Path outFile = outDir.resolve(safeName(currentProgram.getName()) + ".reloc-payload.txt");

		RelocationTable table = currentProgram.getRelocationTable();
		List<Address> pool = addressPool(table);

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
			write("POOL addresses=" + pool.size() + " existingRows=" + table.getSize());

			long fnv = FNV_OFFSET;
			int index = 0;
			int transaction = currentProgram.startTransaction("ls8-m2-payload");
			boolean committed = false;
			try {
				for (Status status : Status.values()) {
					for (int bytesIndex = 0; bytesIndex < 2; bytesIndex++) {
						for (int valuesIndex = 0; valuesIndex < VALUES.length; valuesIndex++) {
							Address address = pool.get(index % pool.size());
							String symbol = SYMBOLS[index % SYMBOLS.length];
							Relocation relocation = add(table, address, status, index,
								VALUES[valuesIndex], bytesIndex == 1, symbol);
							String line = serialize(relocation);
							write("PAYLOAD " + index + " " + line);
							fnv = fnvString(fnv, line);
							index++;
						}
					}
				}
				// Three rows at one address: the "same address, multiple rows" case.
				Address shared = pool.get(0);
				Status[] sharedStatuses = { Status.APPLIED, Status.APPLIED_OTHER, Status.UNKNOWN };
				for (int i = 0; i < sharedStatuses.length; i++) {
					Relocation relocation = add(table, shared, sharedStatuses[i], index,
						new long[] { i + 1L }, i % 2 == 0, "shared-" + i);
					String line = serialize(relocation);
					write("PAYLOAD " + index + " " + line);
					fnv = fnvString(fnv, line);
					index++;
				}
				currentProgram.endTransaction(transaction, true);
				committed = true;
			}
			finally {
				if (!committed) {
					currentProgram.endTransaction(transaction, false);
				}
			}

			write("PAYLOAD-END count=" + index + " fnv=" + String.format("%016x", fnv));
			write("PAYLOAD-SIZE n=" + table.getSize());
			write("RESULT: PASS added=" + index + " size=" + table.getSize());
		}
		finally {
			out = null;
		}
	}

	private Relocation add(RelocationTable table, Address address, Status status, int index,
			long[] values, boolean withBytes, String symbol) {
		int type = 0x100 + index;
		if (withBytes) {
			return table.add(address, status, type, values, BYTES, symbol);
		}
		return table.add(address, status, type, values, BYTE_LENGTH, symbol);
	}

	/**
	 * Distinct addresses already carrying a relocation, in address order. Null-Bytes
	 * rows read their original bytes from memory, so reusing relocation addresses
	 * keeps the payload inside the program's memory.
	 */
	private List<Address> addressPool(RelocationTable table) {
		List<Address> pool = new ArrayList<>();
		Iterator<Relocation> iterator = table.getRelocations();
		Address previous = null;
		while (iterator.hasNext() && pool.size() < ADDRESS_POOL) {
			Address address = iterator.next().getAddress();
			if (previous == null || !previous.equals(address)) {
				pool.add(address);
				previous = address;
			}
		}
		if (!pool.isEmpty()) {
			return pool;
		}
		// Empty program: derive a deterministic pool from the default space.
		AddressFactory factory = currentProgram.getAddressFactory();
		Address base = currentProgram.getMinAddress();
		if (base == null) {
			base = factory.getDefaultAddressSpace().getAddress(0x1000);
		}
		for (int i = 0; i < 8; i++) {
			pool.add(base.add(8L * i));
		}
		return pool;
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
	}

	/** Canonical row text: identical to RelocationReadTrace.serialize. */
	private static String serialize(Relocation relocation) {
		StringBuilder line = new StringBuilder();
		line.append("addr=").append(relocation.getAddress());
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
