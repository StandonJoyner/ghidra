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
// LS-6 M2 writable payload (rulings D1/D2/D3/D4, 2026-12-22).
//
// Scope is D1: only the two symbolID-keyed tables are wired
// (`Function Data` via FunctionAdapterV3, `Thunk Functions` via
// ThunkFunctionAdapterV0), so this payload only writes THOSE rows and their
// `Thunk Functions#0` index. The tag tables are deliberately not touched here
// (their adapters are unwired in M2, and `ls6-m1/run-ls6-function-payload.sh`
// already carries the tag + mapping construction).
//
// Everything is built on a scratch block so no corpus row is rewritten:
//   * one uninitialized block  LS6M2-SCRATCH  at 0x70000000 (4 KiB),
//   * eight functions LS6M2-FLAGS-0..7, one per Flags bit combination of
//     varargs / inline / noReturn (bits 0-2 of the Flags column),
//   * one function with SourceType.USER_DEFINED (signature-source bits 4-6),
//   * the program's first non-default calling convention, when one exists
//     (otherwise the line says SKIP and no claim is made),
//   * void return on one function and a pre-existing composite return on
//     another (the return-storage column follows the return type). The
//     composite is picked from the types the program already has: first a
//     16-byte one, otherwise any existing composite (length recorded and
//     expected=16 satisfied=false). This payload never creates a datatype
//     (see below),
//   * thunk create A->B, thunk create C->D, then thunk clear C->D, so both the
//     insert and the delete direction of `Thunk Functions` + `#0` are exercised
//     and exactly one thunk row survives for the positive index case,
//   * one created function is deleted again (row-level delete path).
//
// No program.save() in this script: headless holds a transaction/lock around
// script execution ("Unable to lock due to active transaction") and saves the
// program when the writable -process pass ends (DA230 section 6 deviation 1).
//
// Guards use existence / equality only -- never `key >= 0`; function row keys
// are symbol ids and may be negative.
//
// No datatype is created here. A new local datatype gets its Source Data Type
// ID from UniversalIdGenerator.nextID(), which is random per JVM; that value is
// also the `Composite Data Types#8` index key, so a created type shows up as a
// one-sided index key on every two-leg run (mask window cannot reach index
// keys). The return type is therefore an existing composite: both legs copy
// the same import, so the type and its UnID are identical on both sides. The
// manifest records name + UnID + actual length; the PAYLOAD-only cross-leg diff
// proves equality. Preference is a 16-byte composite (the original case); when
// the program has none, any existing composite is used and the manifest says
// `expected=16 satisfied=false fallback=determinism`. That length relaxation is
// a determinism concession, not a criterion change: the return type is still an
// existing composite. Only a program with no existing composite at all is a
// GAP, and then the script fails -- it never creates one.
//
// Counters are sampled AFTER the transaction commits, in this same JVM, through
// the public evidence hook FunctionManagerDB.nativeRowWiringCounts() (the switch
// class itself is package-private). `fallbackWarnings` / `unsupportedIterators`
// are the db package's global quantities: read, never attributed per domain.
//
// Writes <output-dir>/<program>.write-manifest.txt:
//   PAYLOAD block=... base=... size=...
//   PAYLOAD flags func=<hex> varargs=.. inline=.. noReturn=..
//   PAYLOAD signatureSource func=<hex> source=USER_DEFINED
//   PAYLOAD callingConvention func=<hex> name=... | PAYLOAD callingConvention SKIP reason=...
//   PAYLOAD returnType func=<hex> type=void
//   PAYLOAD returnType func=<hex> type=existing name=... length=... expected=16
//       satisfied=<true|false> [fallback=determinism reason=...]
//   PAYLOAD returnTypeUnid name=... unid=<hex> path=... origin=pre-existing
//   PAYLOAD returnType GAP reason=no-preexisting-composite   (script then fails)
//   PAYLOAD thunk-create func=<hex> target=<hex>
//   PAYLOAD thunk-clear func=<hex> prior=<hex|null>
//   PAYLOAD delete func=<hex> removed=true
//   PAYLOAD COUNT created=.. flags=8 thunkCreate=2 thunkClear=1 deleted=1
//   WIRING switch=<true|false|unset>
//   WIRING counters rowWrites=.. rowReads=.. nativeDecodes=.. javaDecodes=.. writeRefused=.. deleteRefused=..
//   WIRING globals fallbackWarnings=.. unsupportedIterators=..
//   RESULT: PASS manifest=<name>

import java.io.BufferedWriter;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Comparator;
import java.util.List;

import db.NativeIndexFieldIterator;
import ghidra.app.script.GhidraScript;
import ghidra.program.database.function.FunctionManagerDB;
import ghidra.program.model.address.Address;
import ghidra.program.model.address.AddressSet;
import ghidra.program.model.data.Composite;
import ghidra.program.model.data.DataType;
import ghidra.program.model.data.DataTypeManager;
import ghidra.program.model.data.Structure;
import ghidra.program.model.data.Union;
import ghidra.program.model.data.VoidDataType;
import ghidra.program.model.lang.PrototypeModel;
import ghidra.program.model.listing.Function;
import ghidra.program.model.listing.FunctionManager;
import ghidra.program.model.mem.Memory;
import ghidra.program.model.mem.MemoryBlock;
import ghidra.program.model.symbol.SourceType;

public class FunctionWritePayload extends GhidraScript {

	private static final String SWITCH_PROP = "ghidra.db.nativeFunctionRowCodec.enabled";
	private static final String BLOCK_NAME = "LS6M2-SCRATCH";
	private static final long BLOCK_BASE = 0x70000000L;
	private static final long BLOCK_SIZE = 0x1000L;
	private static final long STEP = 0x100L;
	private static final long BODY = 0x40L;
	private static final int FLAG_FUNCTIONS = 8;

	@Override
	public void run() throws Exception {
		String[] args = getScriptArgs();
		if (args.length != 1) {
			printerr("usage: FunctionWritePayload.java <output-dir>");
			return;
		}
		Path dir = Paths.get(args[0]);
		Files.createDirectories(dir);
		Path manifest = dir.resolve(sanitize(currentProgram.getName()) + ".write-manifest.txt");

		FunctionManager functionManager = currentProgram.getFunctionManager();
		Memory memory = currentProgram.getMemory();
		Address base = currentProgram.getAddressFactory()
				.getDefaultAddressSpace()
				.getAddress(BLOCK_BASE);

		List<String> lines = new ArrayList<>();
		lines.add("PAYLOAD block=" + BLOCK_NAME + " base=" + hex(BLOCK_BASE) + " size=" + hex(BLOCK_SIZE));

		int transaction = currentProgram.startTransaction("ls6-m2-write-payload");
		boolean committed = false;
		try {
			MemoryBlock block = memory.getBlock(BLOCK_NAME);
			if (block == null) {
				memory.createUninitializedBlock(BLOCK_NAME, base, BLOCK_SIZE, false);
			}

			List<Function> flagFunctions = new ArrayList<>();
			for (int i = 0; i < FLAG_FUNCTIONS; i++) {
				Function function = create(functionManager, "LS6M2-FLAGS-" + i, base, i);
				flagFunctions.add(function);
			}

			// Flags bits 0-2: the eight varargs / inline / noReturn combinations.
			for (int i = 0; i < flagFunctions.size(); i++) {
				Function function = flagFunctions.get(i);
				boolean varargs = (i & 1) != 0;
				boolean inline = (i & 2) != 0;
				boolean noReturn = (i & 4) != 0;
				function.setVarArgs(varargs);
				function.setInline(inline);
				function.setNoReturn(noReturn);
				lines.add("PAYLOAD flags func=" + hex(offset(function)) + " varargs=" + varargs +
					" inline=" + inline + " noReturn=" + noReturn);
			}

			// Flags bits 4-6: a non-default signature source.
			Function sourced = flagFunctions.get(0);
			sourced.setSignatureSource(SourceType.USER_DEFINED);
			lines.add("PAYLOAD signatureSource func=" + hex(offset(sourced)) + " source=USER_DEFINED");

			// Calling convention: first alternative the program actually offers.
			String alternative = alternativeCallingConvention(functionManager);
			if (alternative == null) {
				lines.add("PAYLOAD callingConvention SKIP reason=no-alternative");
			}
			else {
				Function custom = flagFunctions.get(3);
				custom.setCallingConvention(alternative);
				lines.add(
					"PAYLOAD callingConvention func=" + hex(offset(custom)) + " name=" + alternative);
			}

			// Return storage follows the return type: void vs an existing composite.
			Function voidReturn = flagFunctions.get(4);
			voidReturn.setReturnType(VoidDataType.dataType, SourceType.USER_DEFINED);
			lines.add("PAYLOAD returnType func=" + hex(offset(voidReturn)) + " type=void");

			Function structReturn = flagFunctions.get(5);
			DataType returnComposite = existingReturnComposite(currentProgram.getDataTypeManager());
			if (returnComposite == null) {
				lines.add("PAYLOAD returnType GAP reason=no-preexisting-composite");
				write(manifest, lines, false);
				throw new IllegalStateException("LS6-M2 payload gap: no pre-existing composite " +
					"data type in " + currentProgram.getName());
			}
			boolean lengthSatisfied = returnComposite.getLength() == 16;
			structReturn.setReturnType(returnComposite, SourceType.USER_DEFINED);
			lines.add("PAYLOAD returnType func=" + hex(offset(structReturn)) + " type=existing name=" +
				returnComposite.getName() + " length=" + returnComposite.getLength() +
				" expected=16 satisfied=" + lengthSatisfied +
				(lengthSatisfied ? ""
						: " fallback=determinism reason=no-preexisting-16-byte-composite"));
			lines.add("PAYLOAD returnTypeUnid name=" + returnComposite.getName() + " unid=" +
				hex(returnComposite.getUniversalID().getValue()) + " path=" +
				returnComposite.getPathName() + " origin=pre-existing");

			// Thunk insert twice, clear once: one thunk row survives.
			Function first = flagFunctions.get(0);
			Function second = flagFunctions.get(1);
			first.setThunkedFunction(second);
			if (first.getThunkedFunction(false) == null) {
				throw new IllegalStateException("thunk create A->B did not stick");
			}
			lines.add("PAYLOAD thunk-create func=" + hex(offset(first)) + " target=" +
				hex(offset(second)));

			Function third = flagFunctions.get(2);
			Function fourth = flagFunctions.get(3);
			third.setThunkedFunction(fourth);
			if (third.getThunkedFunction(false) == null) {
				throw new IllegalStateException("thunk create C->D did not stick");
			}
			lines.add("PAYLOAD thunk-create func=" + hex(offset(third)) + " target=" +
				hex(offset(fourth)));

			Function prior = third.getThunkedFunction(false);
			third.setThunkedFunction(null);
			if (third.getThunkedFunction(false) != null) {
				throw new IllegalStateException("thunk clear C->D did not stick");
			}
			lines.add("PAYLOAD thunk-clear func=" + hex(offset(third)) + " prior=" +
				(prior == null ? "null" : hex(offset(prior))));

			// Row-level delete: create one more function, then remove it.
			Function doomed = create(functionManager, "LS6M2-DELETED", base, FLAG_FUNCTIONS);
			long doomedOffset = offset(doomed);
			if (!functionManager.removeFunction(doomed.getEntryPoint())) {
				throw new IllegalStateException("row delete did not report success");
			}
			if (functionManager.getFunctionAt(doomed.getEntryPoint()) != null) {
				throw new IllegalStateException("row delete left the function behind");
			}
			lines.add("PAYLOAD delete func=" + hex(doomedOffset) + " removed=true");

			lines.add("PAYLOAD COUNT created=" + (FLAG_FUNCTIONS + 1) + " flags=" +
				FLAG_FUNCTIONS + " thunkCreate=2 thunkClear=1 deleted=1");
			currentProgram.endTransaction(transaction, true);
			committed = true;
		}
		finally {
			if (!committed) {
				currentProgram.endTransaction(transaction, false);
			}
		}

		// Sampled after commit, in the JVM that did the writes: the counters are
		// process wide and the adapters only move them while the switch is on.
		lines.add("WIRING switch=" + switchState());
		lines.add("WIRING counters " + FunctionManagerDB.nativeRowWiringCounts());
		lines.add("WIRING globals fallbackWarnings=" + NativeIndexFieldIterator.fallbackWarnings() +
			" unsupportedIterators=" + NativeIndexFieldIterator.unsupportedIterators());

		write(manifest, lines, true);
		println("FunctionWritePayload> " + manifest);
	}

	private Function create(FunctionManager manager, String name, Address base, int slot)
			throws Exception {
		Address entry = base.add(slot * STEP);
		AddressSet body = new AddressSet(entry, entry.add(BODY - 1));
		Function function = manager.createFunction(name, entry, body, SourceType.USER_DEFINED);
		if (function == null) {
			throw new IllegalStateException("function creation failed for " + name);
		}
		return function;
	}

	/**
	 * Returns an existing composite to use as the return type, or null.
	 * Two stages: first a 16-byte composite (the original payload shape), then
	 * any existing composite (length relaxation for determinism, recorded in the
	 * manifest). Candidates must be DB-backed (a real UnID): BuiltIn types have
	 * no UniversalID, so a composite is both pre-existing and evidence-capable.
	 * Ordering is unchanged (structure, union, composite; path; UnID), so both
	 * legs of the same import pick the same type.
	 */
	private static DataType existingReturnComposite(DataTypeManager dataTypeManager) {
		List<DataType> all = new ArrayList<>();
		dataTypeManager.getAllDataTypes(all);
		List<DataType> composites = new ArrayList<>();
		List<DataType> sixteenByte = new ArrayList<>();
		for (DataType dataType : all) {
			if (!(dataType instanceof Composite) || dataType.getUniversalID() == null) {
				continue;
			}
			composites.add(dataType);
			if (dataType.getLength() == 16) {
				sixteenByte.add(dataType);
			}
		}
		sortCandidates(sixteenByte);
		if (!sixteenByte.isEmpty()) {
			return sixteenByte.get(0);
		}
		sortCandidates(composites);
		return composites.isEmpty() ? null : composites.get(0);
	}

	private static void sortCandidates(List<DataType> candidates) {
		Comparator<DataType> order = Comparator.comparingInt(FunctionWritePayload::typeRank)
				.thenComparing(DataType::getPathName)
				.thenComparing(dataType -> dataType.getUniversalID().getValue());
		candidates.sort(order);
	}

	private static int typeRank(DataType dataType) {
		if (dataType instanceof Structure) {
			return 0;
		}
		if (dataType instanceof Union) {
			return 1;
		}
		if (dataType instanceof Composite) {
			return 2;
		}
		return 3;
	}

	private static String alternativeCallingConvention(FunctionManager manager) {
		String defaultName = null;
		PrototypeModel model = manager.getDefaultCallingConvention();
		if (model != null) {
			defaultName = model.getName();
		}
		Collection<String> names = manager.getCallingConventionNames();
		if (names == null) {
			return null;
		}
		for (String name : names) {
			if (name == null || name.isEmpty()) {
				continue;
			}
			if (!name.equals(defaultName)) {
				return name;
			}
		}
		return null;
	}

	private static String switchState() {
		String value = System.getProperty(SWITCH_PROP);
		return value == null ? "unset" : value.trim();
	}

	private static long offset(Function function) {
		return function.getEntryPoint().getOffset();
	}

	private static String hex(long value) {
		return String.format("%016x", value);
	}

	private static String sanitize(String name) {
		return name.replaceAll("[^A-Za-z0-9._-]", "_");
	}

	private static void write(Path path, List<String> lines, boolean pass) throws Exception {
		try (BufferedWriter out = Files.newBufferedWriter(path, StandardCharsets.UTF_8)) {
			for (String line : lines) {
				out.write(line);
				out.write('\n');
			}
			out.write("RESULT: " + (pass ? "PASS" : "FAIL") + " manifest=" + path.getFileName() + "\n");
		}
	}
}
