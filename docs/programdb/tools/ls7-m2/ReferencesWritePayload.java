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
// LS-7 M2 writable payload for the References domain (design §4.4.3 W1-W9,
// §4.4.4 stages A/B/C, §4.4.6 NULL sentinel, §4.4.8 negative key path).
//
// Three modes, one script: the runner drives one headless pass per mode.
//
//   stage-a  writable, reference-row switch FORCED OFF on both legs. Builds the
//            payload store through the product's public API only:
//              * one from-side list just below the threshold (1699 refs, stays a
//                RefListV0 blob),
//              * one at the threshold (the 1700th append converts it into
//                FromBigRefList_<hex> with 1700 rows and a NULL main row),
//              * one past it (1701 rows),
//              * one to-side list at the threshold (BigRefList_<hex>, 1700 rows),
//              * one reference that stage-b moves (moveAddressRange),
//              * 1700 external entry points, so the FROM REFS list keyed -2
//                (`Address.EXT_FROM_ADDRESS`) converts into
//                FromBigRefList_fffffffffffffffe. That name is the 16-character
//                bit pattern of the key; nothing here tests the sign (§4.4.8).
//            Construction is deliberately in a switch-off stage: the row codec
//            and the storage shape are fixed when NativeTableStorage is built
//            (design §4.4.4), so the table-creating pass may not be the counted
//            pass.
//
//   stage-b  writable, switch per leg (java=false, native=true). Row writes,
//            row deletes, delete-to-empty, removeAllReferencesFrom (W7's
//            deleteAll), moveAddressRange and the negative-key table's own
//            append/delete. Seven counters are sampled after every step and
//            once more after commit, in this JVM, through the public evidence
//            hook ReferenceDBManager.nativeRowWiringCounts() (the switch class
//            is package-private). No expectation value lives here: the runner
//            owns the declared expectations (ls7-m2-expectations.json) so the
//            payload can never mark its own homework.
//
//   stage-c  read-only. Counts every declared table with getRecordCount()
//            (getRecordCount, not ">0"), records first/last row key of the two
//            surviving dynamic tables, and lists the tables this payload
//            created (the runner splits oracle entries into baseline vs
//            constructed with that list).
//
// Nothing here calls program.save(): headless holds the transaction/lock while
// a script runs and saves the program at the end of a writable pass (DA230 §6
// deviation 1). No product switch default is changed; the switch is read, never
// written.
//
// Counters are process wide, so every step line carries the delta since the
// previous step. `fallbackWarnings` / `unsupportedIterators` are the db
// package's global quantities: read, never attributed per domain and never
// written as 0 by this script.
//
// Guards use existence / equality only: no `key >= 0`, no `-1` sentinel for a
// key (design §4.4.8). A missing table is printed `state=ABSENT`, never folded
// into rows=0.

import java.io.BufferedWriter;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.List;

import db.DBHandle;
import db.DBRecord;
import db.NativeIndexFieldIterator;
import db.Table;
import ghidra.app.script.GhidraScript;
import ghidra.program.database.ProgramDB;
import ghidra.program.database.map.AddressMap;
import ghidra.program.database.references.ReferenceDBManager;
import ghidra.program.model.address.Address;
import ghidra.program.model.mem.Memory;
import ghidra.program.model.symbol.RefType;
import ghidra.program.model.symbol.Reference;
import ghidra.program.model.symbol.ReferenceIterator;
import ghidra.program.model.symbol.ReferenceManager;
import ghidra.program.model.symbol.SourceType;
import ghidra.program.model.symbol.SymbolTable;
import ghidra.util.task.TaskMonitor;

public class ReferencesWritePayload extends GhidraScript {

	private static final String SWITCH_PROP = "ghidra.db.nativeReferenceRowCodec.enabled";
	private static final String BLOCK_NAME = "LS7M2-SCRATCH";
	private static final long BLOCK_BASE = 0x71000000L;
	private static final long BLOCK_SIZE = 0x02000000L;
	private static final long MOVE_DELTA = 0x00800000L;

	/** BIG_REFLIST_THRESHOLD (`RefList.java:29`); printed as evidence, never written. */
	private static final int THRESHOLD = 1700;

	// From-side anchors (one reference list each).
	private static final long F_SMALL = 0x000010L;
	private static final long F_1700 = 0x000020L;
	private static final long F_1701 = 0x000030L;
	private static final long F_DEL = 0x000050L;
	private static final long T_DEL = 0x000060L;
	private static final long F_UPD = 0x000070L;
	private static final long T_UPD1 = 0x000080L;
	private static final long T_UPD2 = 0x000090L;
	private static final long F_MOVE = 0x0000a0L;
	private static final long T_MOVE = 0x0000b0L;
	// To-side anchor: 1700 distinct from-addresses point at it.
	private static final long T_BIG = 0x000040L;
	// Ranges (each entry is 0x10 apart, so tags stay readable in a dump).
	private static final long RANGE_F_TO = 0x001000L;
	private static final long RANGE_T_SMALL = 0x100000L;
	private static final long RANGE_T_1700 = 0x200000L;
	private static final long RANGE_T_1701 = 0x300000L;
	private static final long RANGE_EXT = 0x400000L;
	private static final long T_NEW = 0x500010L;
	private static final long EXT_NEW = 0x500000L;
	private static final long STEP = 0x10L;

	private static final String MAIN_FROM = "FROM REFS";
	private static final String MAIN_TO = "TO REFS";
	private static final String FROM_PREFIX = "FromBigRefList_";
	private static final String TO_PREFIX = "BigRefList_";

	@Override
	public void run() throws Exception {
		String[] args = getScriptArgs();
		if (args.length != 2) {
			printerr("usage: ReferencesWritePayload.java <write|read> <output-dir>");
			throw new IllegalArgumentException("expected a mode and an output directory");
		}
		String mode = args[0];
		Path dir = Paths.get(args[1]);
		Files.createDirectories(dir);
		String base = sanitize(currentProgram.getName());
		if ("write".equals(mode)) {
			write(dir.resolve(base + ".stage-a-manifest.txt"),
				dir.resolve(base + ".stage-b-manifest.txt"));
		}
		else if ("read".equals(mode)) {
			stageC(dir.resolve(base + ".stage-c-manifest.txt"));
		}
		else {
			printerr("unknown mode: " + mode);
			throw new IllegalArgumentException("unknown mode: " + mode);
		}
	}

	/**
	 * Stages A then B in one process, one writable pass, one save at the end of
	 * the pass (design §4.4.4 table). Stage A forces the switch off so the table
	 * creation is always the Java path; stage B restores the value this JVM was
	 * launched with, so the leg identity stays what the runner set.
	 * <p>
	 * The override is scoped to this method and restored in a {@code finally}.
	 * {@code ReferenceNativeRowSwitch.isEnabled()} reads the property per call, so
	 * the flip takes effect at the stage-B boundary; if a future product build
	 * caches it, stage B would report zeros and criterion 3 fails loudly instead of
	 * silently passing.
	 */
	private void write(Path manifestA, Path manifestB) throws Exception {
		String launch = System.getProperty(SWITCH_PROP, "false").trim();
		String restore = launch.isEmpty() ? "false" : launch;
		try {
			System.setProperty(SWITCH_PROP, "false");
			stageA(manifestA);
			System.setProperty(SWITCH_PROP, restore);
			stageB(manifestB);
		}
		finally {
			System.setProperty(SWITCH_PROP, restore);
		}
	}

	// ------------------------------------------------------------------ stage A
	private void stageA(Path manifest) throws Exception {
		ProgramDB program = (ProgramDB) currentProgram;
		DBHandle handle = program.getDBHandle();
		AddressMap addrMap = program.getAddressMap();
		ReferenceManager refs = program.getReferenceManager();
		SymbolTable symbols = program.getSymbolTable();
		Memory memory = program.getMemory();

		List<String> lines = new ArrayList<>();
		lines.add("STAGE name=A block=" + BLOCK_NAME + " base=" + hex(BLOCK_BASE) + " size=" +
			hex(BLOCK_SIZE) + " threshold=" + THRESHOLD + " switch=" + switchState());

		Table fromTable = handle.getTable(MAIN_FROM);
		Table toTable = handle.getTable(MAIN_TO);
		if (fromTable == null || toTable == null) {
			returnGap(lines, manifest, "reason=anchor-table-missing from=" +
				(fromTable == null ? "ABSENT" : "PRESENT") + " to=" +
				(toTable == null ? "ABSENT" : "PRESENT"));
		}
		if (memory.getBlock(BLOCK_NAME) != null) {
			returnGap(lines, manifest, "reason=scratch-block-exists name=" + BLOCK_NAME);
		}

		// Baseline, measured on the untouched source store before any write. The
		// negative key is NOT a fresh row: both corpora already carry references
		// from Address.EXT_FROM_ADDRESS (npp one, node 7629 = the DA231 M1
		// FromBigRefList_fffffffffffffffe source row count), so that list's
		// expectation is "baseline here + 1700 constructed", never a flat 1700.
		long negKey = addrMap.getKey(Address.EXT_FROM_ADDRESS, false);
		DBRecord negRow = getRecord(fromTable, negKey);
		int negRefs = negRow == null ? 0 : negRow.getIntValue(refCountCol(fromTable));
		int negDataCol = indexOf(fromTable.getSchema().getFieldNames(), "Ref Data");
		boolean negBlob = negRow != null && negDataCol >= 0 &&
			negRow.getBinaryData(negDataCol) != null;
		Table negBefore = handle.getTable(dynName(addrMap, Address.EXT_FROM_ADDRESS, true));
		long negRowsBefore = negBefore == null ? 0 : negBefore.getRecordCount();
		boolean negRowNew = negRow == null;

		long baseFrom = fromTable.getRecordCount();
		long baseTo = toTable.getRecordCount();
		lines.add("BASE table=" + token(MAIN_FROM) + " rows=" + baseFrom);
		lines.add("BASE table=" + token(MAIN_TO) + " rows=" + baseTo);
		lines.add("BASE key=" + Long.toHexString(negKey) + " present=" + (negRow == null ? 0 : 1) +
			" refs=" + (negRow == null ? "ABSENT" : Integer.toString(negRefs)) + " blob=" +
			(negBlob ? 1 : 0) + " dynRows=" +
			(negBefore == null ? "ABSENT" : Long.toString(negRowsBefore)) + " rowNew=" +
			(negRowNew ? 1 : 0));

		for (long offset : new long[] { F_SMALL, F_1700, F_1701, F_MOVE, F_DEL, F_UPD }) {
			if (refs.getReferencesFrom(addr(offset)).length != 0) {
				returnGap(lines, manifest, "reason=anchor-not-empty offset=" + hex(offset));
			}
		}

		int tx = currentProgram.startTransaction("ls7-m2-stage-a");
		boolean committed = false;
		try {
			try {
				memory.createUninitializedBlock(BLOCK_NAME, addr(BLOCK_BASE), BLOCK_SIZE, false);
			}
			catch (Exception e) {
				returnGap(lines, manifest, "reason=scratch-block-unavailable detail=" +
					e.getClass().getSimpleName());
			}

			// (1) 1699 refs: stays below the threshold, so the main row keeps a blob.
			appendRefs(refs, addr(F_SMALL), RANGE_T_SMALL, THRESHOLD - 1, "small");
			// (2) 1700 refs: the 1700th append converts the list.
			appendRefs(refs, addr(F_1700), RANGE_T_1700, THRESHOLD, "1700");
			// (3) 1701 refs: converted list, one row past the boundary.
			appendRefs(refs, addr(F_1701), RANGE_T_1701, THRESHOLD + 1, "1701");
			// (4) 1700 refs into one to-address: the to-side list converts too.
			appendRefsTo(refs, RANGE_F_TO, addr(T_BIG), THRESHOLD, "to-big");
			// (5) 1700 external entry points: FROM REFS key -2 converts.
			appendEntryPoints(symbols, RANGE_EXT, THRESHOLD, "neg-key");
			// (6) the one reference stage-b moves.
			Reference moved = refs.addMemoryReference(addr(F_MOVE), addr(T_MOVE), RefType.READ,
				SourceType.USER_DEFINED, 0);
			if (moved == null) {
				throw new IllegalStateException("the moved reference did not land");
			}

			currentProgram.endTransaction(tx, true);
			committed = true;
		}
		finally {
			if (!committed) {
				currentProgram.endTransaction(tx, false);
			}
		}

		// Post-construction shape, read back through the table API, not through
		// the reference manager (so a reader bug cannot make the assertions pass).
		// Three independent verdicts are kept apart on purpose (anchor / accounting
		// / shape): one boolean shared by two CHECK lines makes a single defect turn
		// several lines red and hides which layer broke.
		boolean boundaryOk = true;
		boolean indices = true;
		slot(lines, "main_from", MAIN_FROM, "main", handle);
		slot(lines, "main_to", MAIN_TO, "main", handle);
		boundaryOk &= boundary(lines, "dyn_from_small", addrMap, addr(F_SMALL), true,
			THRESHOLD - 1, handle);
		boundaryOk &= boundary(lines, "dyn_from_1700", addrMap, addr(F_1700), true, THRESHOLD,
			handle);
		boundaryOk &= boundary(lines, "dyn_from_1701", addrMap, addr(F_1701), true,
			THRESHOLD + 1, handle);
		boundaryOk &= boundary(lines, "dyn_to_big", addrMap, addr(T_BIG), false, THRESHOLD, handle);
		// The negative-key list is baseline + 1700, not a flat 1700.
		boundaryOk &= boundary(lines, "dyn_neg", addrMap, Address.EXT_FROM_ADDRESS, true,
			negRefs + THRESHOLD, handle);
		indices &= indexSlot(lines, "idx_from_small", addrMap, addr(F_SMALL), true, handle, false);
		indices &= indexSlot(lines, "idx_from_1700", addrMap, addr(F_1700), true, handle, true);
		indices &= indexSlot(lines, "idx_from_1701", addrMap, addr(F_1701), true, handle, true);
		indices &= indexSlot(lines, "idx_to_big", addrMap, addr(T_BIG), false, handle, true);
		indices &= indexSlot(lines, "idx_neg", addrMap, Address.EXT_FROM_ADDRESS, true, handle,
			true);
		constructed(lines, "dyn_from_1700", addrMap, addr(F_1700), true, handle);
		constructed(lines, "dyn_from_1701", addrMap, addr(F_1701), true, handle);
		constructed(lines, "dyn_to_big", addrMap, addr(T_BIG), false, handle);
		if (!negRowNew) {
			// The table existed in the source store, so the payload did not create
			// it: the oracle denominator must count it as M1 baseline, not as new.
			lines.add("PREEXISTING slot=dyn_neg name=" +
				dynName(addrMap, Address.EXT_FROM_ADDRESS, true) + " rowsBefore=" + negRowsBefore);
		}
		else {
			constructed(lines, "dyn_neg", addrMap, Address.EXT_FROM_ADDRESS, true, handle);
		}

		// Merge accounting: every construction target that must be its own row is
		// checked by reference count, so a silent merge cannot hide inside a
		// correct-looking total. Anchors: 1699 / 1700 / 1701 / 1700 / 1.
		// The direction follows the slot's meaning: four slots anchor a from-side
		// list (their target), while `dyn_to_big` anchors a to-side list, so it is
		// the 1700 references *into* T_BIG that must be counted. Reading it with
		// getReferencesFrom() would always return 0 and the anchor would be blind.
		boolean anchorMatches = true;
		anchorMatches &= anchor(lines, "dyn_from_small", addr(F_SMALL), THRESHOLD - 1, refs, false);
		anchorMatches &= anchor(lines, "dyn_from_1700", addr(F_1700), THRESHOLD, refs, false);
		anchorMatches &= anchor(lines, "dyn_from_1701", addr(F_1701), THRESHOLD + 1, refs, false);
		anchorMatches &= anchor(lines, "dyn_to_big", addr(T_BIG), THRESHOLD, refs, true);
		anchorMatches &= anchor(lines, "move", addr(F_MOVE), 1, refs, false);
		// The 1700 from-addresses of the to-side list are their own check line: a
		// merge there is neither an anchor miss nor an accounting miss.
		boolean mergeMatches = toSideMerge(lines, refs, THRESHOLD);
		long fromDelta = fromTable.getRecordCount() - baseFrom;
		long toDelta = toTable.getRecordCount() - baseTo;
		long modelFrom = 1704 + (negRowNew ? 1 : 0);
		long fromAfter = fromTable.getRecordCount();
		long toAfter = toTable.getRecordCount();
		boolean acctMatches = fromDelta == modelFrom && toDelta == 6802;
		boolean shapeMatches = boundaryOk && indices;
		lines.add("AFTER-A table=" + token(MAIN_FROM) + " rows=" + fromAfter + " delta=" +
			fromDelta + " model=" + modelFrom + " match=" + (fromDelta == modelFrom ? 1 : 0));
		lines.add("AFTER-A table=" + token(MAIN_TO) + " rows=" + toAfter + " delta=" + toDelta +
			" model=6802 match=" + (toDelta == 6802 ? 1 : 0));
		lines.add("ACCT from_delta=" + fromDelta + " from_model=" + modelFrom + " to_delta=" +
			toDelta + " to_model=6802 negRowNew=" + (negRowNew ? 1 : 0) + " acctMatches=" +
			(acctMatches ? 1 : 0));

		dynKey(lines, "dyn_neg", addrMap, Address.EXT_FROM_ADDRESS, true, handle);
		dynKey(lines, "dyn_from_1701", addrMap, addr(F_1701), true, handle);

		long[] counters = counters();
		lines.add("WIRING stage=A switch=" + switchState() + " counters " + countersText(counters));
		lines.add("WIRING stage=A globals fallbackWarnings=" +
			NativeIndexFieldIterator.fallbackWarnings() + " unsupportedIterators=" +
			NativeIndexFieldIterator.unsupportedIterators());

		boolean zero = true;
		for (long value : counters) {
			zero &= value == 0;
		}
		lines.add("ZERO stage=A sevenCountersAllZero=" + zero);
		// One flag per layer; no flag is allowed to stand in for another.
		lines.add("SHAPE stage=A anchorMatches=" + anchorMatches + " acctMatches=" + acctMatches +
			" shapeMatches=" + shapeMatches + " indicesPaired=" + indices + " mergeMatches=" +
			mergeMatches);
		boolean pass = zero && anchorMatches && acctMatches && shapeMatches && mergeMatches;
		write(manifest, lines, pass, "stage=A");
		if (!zero) {
			throw new IllegalStateException("stage A is switch-off but a counter moved: " +
				countersText(counters));
		}
		if (!anchorMatches) {
			throw new IllegalStateException("stage A: an anchor list does not hold the modelled refs" +
				" (see ANCHOR)");
		}
		if (!acctMatches) {
			throw new IllegalStateException(
				"stage A: FROM/TO REFS row delta does not match the constructed model (see ACCT)");
		}
		if (!shapeMatches) {
			throw new IllegalStateException("stage A: a constructed table is missing its shape or" +
				" its #0 index sibling (see BOUNDARY/IDX)");
		}
		if (!mergeMatches) {
			throw new IllegalStateException("stage A: a to-side from-address carries more than one" +
				" reference (see MERGE)");
		}
		println("ReferencesWritePayload> " + manifest);
	}

	// ------------------------------------------------------------------ stage B
	private void stageB(Path manifest) throws Exception {
		ProgramDB program = (ProgramDB) currentProgram;
		ReferenceManager refs = program.getReferenceManager();
		SymbolTable symbols = program.getSymbolTable();

		List<String> lines = new ArrayList<>();
		lines.add("STAGE name=B switch=" + switchState());

		long[] prev = counters();
		long[] total = counters();
		String failure = null;
		int tx = currentProgram.startTransaction("ls7-m2-stage-b");
		boolean committed = false;
		try {
			// B1: new reference, both sides are fresh small lists (W1 + W3).
			check(refs.addMemoryReference(addr(F_DEL), addr(T_DEL), RefType.READ,
				SourceType.USER_DEFINED, 0), "B1");
			prev = step(lines, "B1", "small-create", "ReferenceManager.addMemoryReference", prev, "");
			Reference doomed = refs.getReferencesFrom(addr(F_DEL)).length == 1
					? refs.getReferencesFrom(addr(F_DEL))[0]
					: null;
			if (doomed == null) {
				throw new IllegalStateException("B1 did not leave exactly one reference");
			}

			// B2: delete it; both side lists fall to empty (W2 + W4).
			refs.delete(doomed);
			prev = step(lines, "B2", "small-delete", "ReferenceManager.delete", prev,
				"remaining=" + refs.getReferencesFrom(addr(F_DEL)).length);

			// B3: two refs on one small list (second one rewrites the main row, W8)
			// and then a reference-type update, which rewrites both main rows.
			Reference upd = refs.addMemoryReference(addr(F_UPD), addr(T_UPD1), RefType.READ,
				SourceType.USER_DEFINED, 0);
			check(upd, "B3a");
			prev = step(lines, "B3a", "small-create-2", "ReferenceManager.addMemoryReference",
				prev, "");
			check(refs.addMemoryReference(addr(F_UPD), addr(T_UPD2), RefType.READ,
				SourceType.USER_DEFINED, 0), "B3b");
			prev = step(lines, "B3b", "small-append-blob", "ReferenceManager.addMemoryReference",
				prev, "");
			Reference retyped = refs.updateRefType(upd, RefType.WRITE);
			if (retyped == null || retyped.getReferenceType() != RefType.WRITE) {
				throw new IllegalStateException("B3c: the reference type change did not stick");
			}
			prev = step(lines, "B3c", "small-update-body", "ReferenceManager.updateRefType", prev,
				"");

			// B4: append one row to a big from-list (W5 plus the main-row rewrite).
			check(refs.addMemoryReference(addr(F_1700), addr(T_NEW), RefType.READ,
				SourceType.USER_DEFINED, 0), "B4");
			prev = step(lines, "B4", "big-append", "ReferenceManager.addMemoryReference", prev, "");

			// B5: delete one row from the same big list (W6, list stays non-empty).
			Reference[] inBig = refs.getReferencesFrom(addr(F_1700));
			if (inBig.length != THRESHOLD + 1) {
				throw new IllegalStateException("B5 precondition: F_1700 has " + inBig.length +
					" references, expected " + (THRESHOLD + 1));
			}
			refs.delete(inBig[0]);
			prev = step(lines, "B5", "big-delete", "ReferenceManager.delete", prev,
				"remaining=" + refs.getReferencesFrom(addr(F_1700)).length);

			// B6: delete every row of the 1701-row list one by one. The last delete
			// is the W6 -> W7 path (deleteAll on an already empty table, then the
			// main row), so its delta differs from the other 1700 by design.
			Reference[] victims = refs.getReferencesFrom(addr(F_1701));
			if (victims.length != THRESHOLD + 1) {
				throw new IllegalStateException("B6 precondition: F_1701 has " + victims.length +
					" references, expected " + (THRESHOLD + 1));
			}
			long[] uniformBase = counters();
			long[] uniformStep = null;
			long[] lastStep = null;
			boolean uniform = true;
			for (int i = 0; i < victims.length; i++) {
				long[] before = counters();
				refs.delete(victims[i]);
				long[] after = counters();
				long[] delta = delta(after, before);
				if (i < victims.length - 1) {
					if (uniformStep == null) {
						uniformStep = delta;
					}
					else if (!same(uniformStep, delta)) {
						uniform = false;
					}
				}
				else {
					lastStep = delta;
				}
			}
			prev = stepPair(lines, "B6", "big-delete-to-empty", "ReferenceManager.delete", prev,
				counters(), "n=" + victims.length + " uniform=" + uniform +
					" stepWrites=" + (uniformStep == null ? -1 : uniformStep[0]) +
					" stepDeletes=" + (uniformStep == null ? -1 : uniformStep[1]) +
					" lastWrites=" + (lastStep == null ? -1 : lastStep[0]) +
					" lastDeletes=" + (lastStep == null ? -1 : lastStep[1]));
			long[] b6 = delta(counters(), uniformBase);
			lines.add("UNIFORM id=B6 n=" + victims.length + " uniform=" + uniform +
				" stepWrites=" + (uniformStep == null ? -1 : uniformStep[0]) +
				" stepDeletes=" + (uniformStep == null ? -1 : uniformStep[1]) +
				" lastWrites=" + (lastStep == null ? -1 : lastStep[0]) +
				" lastDeletes=" + (lastStep == null ? -1 : lastStep[1]) +
				" totalWrites=" + b6[0] + " totalDeletes=" + b6[1]);
			if (!uniform || lastStep == null) {
				throw new IllegalStateException("B6: the per-reference delta is not uniform");
			}

			// B7: removeAllReferencesFrom on the other big list (W7 deleteAll with
			// rows present, one TO row per reference, then the main row).
			refs.removeAllReferencesFrom(addr(F_1700));
			prev = step(lines, "B7", "remove-all-from", "ReferenceManager.removeAllReferencesFrom",
				prev, "remaining=" + refs.getReferencesFrom(addr(F_1700)).length);

			// B8: move a one-byte range holding a single reference (W9 + W4 on the
			// way out, W1 + W3 on the way in; the to-address is outside the range).
			((ReferenceDBManager) refs).moveAddressRange(addr(F_MOVE), addr(F_MOVE + MOVE_DELTA),
				1, TaskMonitor.DUMMY);
			int atOld = refs.getReferencesFrom(addr(F_MOVE)).length;
			int atNew = refs.getReferencesFrom(addr(F_MOVE + MOVE_DELTA)).length;
			prev = step(lines, "B8", "move-address-range",
				"ReferenceDBManager.moveAddressRange", prev,
				"old=" + atOld + " new=" + atNew);
			if (atOld != 0 || atNew != 1) {
				throw new IllegalStateException("B8: the move left old=" + atOld + " new=" + atNew);
			}

			// B9/B10: the negative-key table (FROM REFS key -2) gets its own append
			// and delete, so the write coverage is not limited to positive keys.
			symbols.addExternalEntryPoint(addr(EXT_NEW));
			prev = step(lines, "B9", "negative-key-append", "SymbolTable.addExternalEntryPoint",
				prev, "");
			symbols.removeExternalEntryPoint(addr(EXT_NEW));
			prev = step(lines, "B10", "negative-key-delete",
				"SymbolTable.removeExternalEntryPoint", prev, "");

			total = counters();
			currentProgram.endTransaction(tx, true);
			committed = true;
		}
		catch (Exception e) {
			failure = e.getClass().getSimpleName() + ": " + e.getMessage();
			throw e;
		}
		finally {
			if (!committed) {
				currentProgram.endTransaction(tx, false);
			}
		}

		long[] afterCommit = counters();
		lines.add("TOTAL " + countersText(total));
		lines.add("AFTER-COMMIT " + countersText(afterCommit));
		lines.add("AFTER-COMMIT same=" + same(total, afterCommit));
		lines.add("REFUSE-COUNT writeRefused=" + total[5] + " deleteRefused=" + total[6]);
		lines.add("WIRING stage=B switch=" + switchState() + " counters " + countersText(total));
		lines.add("WIRING stage=B globals fallbackWarnings=" +
			NativeIndexFieldIterator.fallbackWarnings() + " unsupportedIterators=" +
			NativeIndexFieldIterator.unsupportedIterators());

		boolean steady = same(total, afterCommit);
		write(manifest, lines, failure == null && steady, "stage=B " +
			(failure == null ? "" : "failure=" + failure.replace(' ', '_')));
		if (!steady) {
			throw new IllegalStateException("stage B: counters changed after commit");
		}
		println("ReferencesWritePayload> " + manifest);
	}

	// ------------------------------------------------------------------ stage C
	private void stageC(Path manifest) throws Exception {
		ProgramDB program = (ProgramDB) currentProgram;
		DBHandle handle = program.getDBHandle();
		AddressMap addrMap = program.getAddressMap();

		List<String> lines = new ArrayList<>();
		lines.add("STAGE name=C switch=" + switchState());
		count(lines, "main_from", MAIN_FROM, "main", handle);
		count(lines, "main_to", MAIN_TO, "main", handle);
		count(lines, "dyn_from_small", dynName(addrMap, addr(F_SMALL), true), "main", handle);
		count(lines, "dyn_from_1700", dynName(addrMap, addr(F_1700), true), "main", handle);
		count(lines, "dyn_from_1701", dynName(addrMap, addr(F_1701), true), "main", handle);
		count(lines, "dyn_to_big", dynName(addrMap, addr(T_BIG), false), "main", handle);
		count(lines, "dyn_neg", dynName(addrMap, Address.EXT_FROM_ADDRESS, true), "main", handle);
		count(lines, "idx_from_small", addrMap, addr(F_SMALL), true, handle);
		count(lines, "idx_from_1700", addrMap, addr(F_1700), true, handle);
		count(lines, "idx_from_1701", addrMap, addr(F_1701), true, handle);
		count(lines, "idx_to_big", addrMap, addr(T_BIG), false, handle);
		count(lines, "idx_neg", addrMap, Address.EXT_FROM_ADDRESS, true, handle);
		dynKey(lines, "dyn_neg", addrMap, Address.EXT_FROM_ADDRESS, true, handle);
		dynKey(lines, "dyn_to_big", addrMap, addr(T_BIG), false, handle);
		lines.add("REFDATA main_from=" + refDataKind(handle, MAIN_FROM) + " main_to=" +
			refDataKind(handle, MAIN_TO));
		write(manifest, lines, true, "stage=C");
		println("ReferencesWritePayload> " + manifest);
	}

	// ------------------------------------------------------------------ payload
	private void appendRefs(ReferenceManager refs, Address from, long range, int count, String tag) {
		for (int i = 0; i < count; i++) {
			Address to = addr(range + i * STEP);
			Reference ref = refs.addMemoryReference(from, to, RefType.READ,
				SourceType.USER_DEFINED, 0);
			if (ref == null) {
				throw new IllegalStateException(tag + ": addMemoryReference returned null at i=" + i);
			}
		}
	}

	private void appendRefsTo(ReferenceManager refs, long range, Address to, int count,
			String tag) {
		for (int i = 0; i < count; i++) {
			Address from = addr(range + i * STEP);
			Reference ref = refs.addMemoryReference(from, to, RefType.READ,
				SourceType.USER_DEFINED, 0);
			if (ref == null) {
				throw new IllegalStateException(tag + ": addMemoryReference returned null at i=" + i);
			}
		}
	}

	private void appendEntryPoints(SymbolTable symbols, long range, int count, String tag) {
		for (int i = 0; i < count; i++) {
			Address target = addr(range + i * STEP);
			symbols.addExternalEntryPoint(target);
			if (!symbols.isExternalEntryPoint(target)) {
				throw new IllegalStateException(tag + ": entry point did not stick at i=" + i);
			}
		}
	}

	// ------------------------------------------------------------------ evidence
	private boolean boundary(List<String> lines, String slot, AddressMap addrMap, Address address,
			boolean isFrom, int refs, DBHandle handle) {
		String name = dynName(addrMap, address, isFrom);
		Table table = handle.getTable(name);
		long key = addrMap.getKey(address, false);
		Table main = handle.getTable(isFrom ? MAIN_FROM : MAIN_TO);
		DBRecord row = main == null ? null : getRecord(main, key);
		int refDataCol = main == null ? -1 : indexOf(main.getSchema().getFieldNames(), "Ref Data");
		boolean sentinel = row != null && refDataCol >= 0 && row.getBinaryData(refDataCol) == null;
		String state = table == null ? "ABSENT" : "PRESENT";
		String line = "BOUNDARY slot=" + slot + " refs=" + refs + " threshold=" + THRESHOLD +
			" converted=" + (table != null ? 1 : 0) + " table=" + state;
		if (table != null) {
			line += " rows=" + table.getRecordCount();
		}
		int mainRowRefs = row == null ? -1 : row.getIntValue(refCountCol(main));
		line += " mainRow=" + (row == null ? "ABSENT" : "PRESENT") + " mainRowNull=" +
			(sentinel ? 1 : 0) + " mainRowRefs=" +
			(row == null ? "ABSENT" : Integer.toString(mainRowRefs));
		// The table name goes last: a name may contain spaces ("FROM REFS") and every
		// field before it is a plain key=value token.
		lines.add(line + " name=" + name);

		boolean converted = refs >= THRESHOLD;
		if (!converted) {
			return table == null && row != null && !sentinel && mainRowRefs == refs;
		}
		return table != null && table.getRecordCount() == refs && row != null && sentinel &&
			mainRowRefs == refs;
	}

	private void dynKey(List<String> lines, String slot, AddressMap addrMap, Address address,
			boolean isFrom, DBHandle handle) {
		Table table = handle.getTable(dynName(addrMap, address, isFrom));
		if (table == null) {
			lines.add("DYNKEY slot=" + slot + " state=ABSENT");
			return;
		}
		long rows = 0;
		long first = 0;
		long last = 0;
		boolean seen = false;
		try {
			db.RecordIterator it = table.iterator();
			while (it.hasNext()) {
				long key = it.next().getKey();
				if (!seen) {
					first = key;
					seen = true;
				}
				last = key;
				rows++;
			}
		}
		catch (Exception e) {
			lines.add("DYNKEY slot=" + slot + " state=ERROR detail=" + e.getClass().getSimpleName());
			return;
		}
		lines.add("DYNKEY slot=" + slot + " state=PRESENT rows=" + rows + " first=" + hex(first) +
			" last=" + hex(last));
	}

	private void constructed(List<String> lines, String slot, AddressMap addrMap, Address address,
			boolean isFrom, DBHandle handle) {
		String name = dynName(addrMap, address, isFrom);
		if (handle.getTable(name) == null) {
			return;
		}
		lines.add("CONSTRUCTED slot=" + slot + " name=" + name);
		lines.add("CONSTRUCTED slot=" + slot + " name=" + name + "#0");
	}

	private void slot(List<String> lines, String slot, String name, String kind, DBHandle handle) {
		Table table = handle.getTable(name);
		if (table == null) {
			lines.add("TABLE slot=" + slot + " kind=" + kind + " state=ABSENT name=" + name);
			return;
		}
		lines.add("TABLE slot=" + slot + " kind=" + kind + " state=PRESENT rows=" +
			table.getRecordCount() + " name=" + name);
	}

	/**
	 * Stage C count for an index slot: `rows` is the number of index entries (what
	 * `dbdump --list` reports for the `<table>#<column>` label), `mainRows` is the
	 * primary table's record count. The Java side has no table named `<table>#0`,
	 * so the entries are counted through the index iterator.
	 */
	private void count(List<String> lines, String slot, AddressMap addrMap, Address address,
			boolean isFrom, DBHandle handle) {
		String label = dynName(addrMap, address, isFrom) + "#0";
		Table table = handle.getTable(dynName(addrMap, address, isFrom));
		if (table == null) {
			lines.add("COUNT slot=" + slot + " kind=index state=ABSENT name=" + label);
			return;
		}
		int[] columns = table.getIndexedColumns();
		long mainRows = table.getRecordCount();
		long entries = -1;
		if (columns.length == 1) {
			try {
				long count = 0;
				db.RecordIterator it = table.indexIterator(0);
				while (it.hasNext()) {
					it.next();
					count++;
				}
				entries = count;
			}
			catch (Exception e) {
				entries = -1;
			}
		}
		lines.add("COUNT slot=" + slot + " kind=index state=PRESENT rows=" +
			(entries < 0 ? "ERROR" : Long.toString(entries)) + " mainRows=" + mainRows +
			" columns=" + (columns.length == 0 ? "none" : join(columns)) + " name=" + label);
	}

	/**
	 * Index sibling probe. The `<table>#<column>` label is synthesized by the
	 * native reader from the master record's indexedColumn (native_reader.rs
	 * `label()`), and the Java side has no such table name: the backing table
	 * carries the primary table's name, so `DBHandle.getTable(name + "#0")`
	 * returns null. Reach it the way the product does: getIndexedColumns() +
	 * indexIterator(column), and count the entries.
	 */
	private boolean indexSlot(List<String> lines, String slot, AddressMap addrMap, Address address,
			boolean isFrom, DBHandle handle, boolean expectPresent) {
		String name = dynName(addrMap, address, isFrom);
		Table table = handle.getTable(name);
		if (table == null) {
			lines.add("IDX slot=" + slot + " table=" + name + "#? state=ABSENT expectPresent=" +
				(expectPresent ? 1 : 0));
			return !expectPresent;
		}
		int[] columns = table.getIndexedColumns();
		long rows = table.getRecordCount();
		long entries = -1;
		if (columns.length == 1) {
			try {
				long count = 0;
				db.RecordIterator it = table.indexIterator(0);
				while (it.hasNext()) {
					it.next();
					count++;
				}
				entries = count;
			}
			catch (Exception e) {
				entries = -1;
			}
		}
		boolean paired = columns.length == 1 && columns[0] == 0 && entries == rows;
		lines.add("IDX slot=" + slot + " state=PRESENT table=" + name + "#0" + " columns=" +
			(columns.length == 0 ? "none" : join(columns)) + " entries=" +
			(entries < 0 ? "ERROR" : Long.toString(entries)) + " rows=" + rows + " paired=" +
			(paired ? 1 : 0) + " expectPresent=" + (expectPresent ? 1 : 0));
		return expectPresent && paired;
	}

	/**
	 * Counts the references anchored at {@code address} in the slot's own
	 * direction and compares them with the model. {@code toSide} walks
	 * {@link ReferenceManager#getReferencesTo(Address)} (a ReferenceIterator) for
	 * a to-side list ({@code dyn_to_big}) and indexes
	 * {@link ReferenceManager#getReferencesFrom(Address)} for the four from-side
	 * lists. The direction is printed so the runner can assert it, instead of
	 * trusting that the count came from the right getter.
	 */
	private boolean anchor(List<String> lines, String slot, Address address, int expected,
			ReferenceManager refs, boolean toSide) {
		int actual;
		if (toSide) {
			actual = 0;
			ReferenceIterator into = refs.getReferencesTo(address);
			while (into.hasNext()) {
				into.next();
				actual++;
			}
		}
		else {
			actual = refs.getReferencesFrom(address).length;
		}
		lines.add("ANCHOR slot=" + slot + " addr=" + address + " dir=" + (toSide ? "to" : "from") +
			" refs=" + actual + " expected=" + expected + " match=" + (actual == expected ? 1 : 0));
		return actual == expected;
	}

	private boolean toSideMerge(List<String> lines, ReferenceManager refs, int count) {
		int mismatches = 0;
		int firstBad = -1;
		for (int i = 0; i < count; i++) {
			int actual = refs.getReferencesFrom(addr(RANGE_F_TO + i * STEP)).length;
			if (actual != 1) {
				mismatches++;
				if (firstBad < 0) {
					firstBad = i;
				}
			}
		}
		lines.add("MERGE slot=to_side_froms n=" + count + " eachRefs=1 mismatches=" + mismatches +
			" firstBad=" + firstBad);
		return mismatches == 0;
	}

	private static String join(int[] values) {
		StringBuilder text = new StringBuilder();
		for (int i = 0; i < values.length; i++) {
			if (i > 0) {
				text.append(',');
			}
			text.append(values[i]);
		}
		return text.toString();
	}

	private void count(List<String> lines, String slot, String name, String kind, DBHandle handle) {
		Table table = handle.getTable(name);
		if (table == null) {
			lines.add("COUNT slot=" + slot + " kind=" + kind + " state=ABSENT name=" + name);
			return;
		}
		lines.add("COUNT slot=" + slot + " kind=" + kind + " state=PRESENT rows=" +
			table.getRecordCount() + " name=" + name);
	}

	private String refDataKind(DBHandle handle, String name) {
		Table table = handle.getTable(name);
		if (table == null) {
			return "ABSENT";
		}
		int refDataCol = indexOf(table.getSchema().getFieldNames(), "Ref Data");
		int nulls = 0;
		int blobs = 0;
		try {
			db.RecordIterator it = table.iterator();
			while (it.hasNext()) {
				DBRecord rec = it.next();
				if (refDataCol < 0 || rec.getBinaryData(refDataCol) == null) {
					nulls++;
				}
				else {
					blobs++;
				}
			}
		}
		catch (Exception e) {
			return "ERROR";
		}
		return "null=" + nulls + ",blob=" + blobs;
	}

	// ------------------------------------------------------------------ helpers
	private long[] step(List<String> lines, String id, String op, String api, long[] prev,
			String extra) {
		long[] now = counters();
		return stepPair(lines, id, op, api, prev, now, extra);
	}

	private long[] stepPair(List<String> lines, String id, String op, String api, long[] prev,
			long[] now, String extra) {
		long[] delta = delta(now, prev);
		lines.add("STEP id=" + id + " op=" + op + " api=" + api + " writes=" + delta[0] +
			" deletes=" + delta[1] + " rowReads=" + delta[2] + " nativeDecodes=" + delta[3] +
			" javaDecodes=" + delta[4] + " writeRefused=" + delta[5] + " deleteRefused=" +
			delta[6] + (extra.isEmpty() ? "" : " " + extra));
		return now;
	}

	private static long[] delta(long[] now, long[] before) {
		long[] out = new long[now.length];
		for (int i = 0; i < now.length; i++) {
			out[i] = now[i] - before[i];
		}
		return out;
	}

	private static boolean same(long[] left, long[] right) {
		if (left.length != right.length) {
			return false;
		}
		for (int i = 0; i < left.length; i++) {
			if (left[i] != right[i]) {
				return false;
			}
		}
		return true;
	}

	private static String countersText(long[] values) {
		return "rowWrites=" + values[0] + " rowDeletes=" + values[1] + " rowReads=" + values[2] +
			" nativeDecodes=" + values[3] + " javaDecodes=" + values[4] + " writeRefused=" +
			values[5] + " deleteRefused=" + values[6];
	}

	private static long[] counters() {
		String[] keys = { "rowWrites", "rowDeletes", "rowReads", "nativeDecodes", "javaDecodes",
			"writeRefused", "deleteRefused" };
		long[] values = new long[keys.length];
		String text = ReferenceDBManager.nativeRowWiringCounts();
		for (String token : text.trim().split("\\s+")) {
			int eq = token.indexOf('=');
			if (eq <= 0) {
				continue;
			}
			String key = token.substring(0, eq);
			for (int i = 0; i < keys.length; i++) {
				if (keys[i].equals(key)) {
					values[i] = Long.parseLong(token.substring(eq + 1));
				}
			}
		}
		return values;
	}

	private static void check(Reference ref, String id) {
		if (ref == null) {
			throw new IllegalStateException(id + ": the product API returned null");
		}
	}

	private String dynName(AddressMap addrMap, Address address, boolean isFrom) {
		long key = addrMap.getKey(address, false);
		return (isFrom ? FROM_PREFIX : TO_PREFIX) + Long.toHexString(key);
	}

	private static DBRecord getRecord(Table table, long key) {
		try {
			return table.getRecord(key);
		}
		catch (Exception e) {
			return null;
		}
	}

	private static int refCountCol(Table table) {
		int col = indexOf(table.getSchema().getFieldNames(), "Number of Refs");
		return col < 0 ? 0 : col;
	}

	// Column ordinal marker only: column indexes are never negative, so -1 cannot
	// collide with a column. Key-level absence never uses -1 (design §4.4.8).
	private static int indexOf(String[] names, String wanted) {
		for (int i = 0; i < names.length; i++) {
			if (names[i].equals(wanted)) {
				return i;
			}
		}
		return -1;
	}

	private Address addr(long offset) {
		return currentProgram.getAddressFactory().getDefaultAddressSpace().getAddress(
			BLOCK_BASE + offset);
	}

	private static String switchState() {
		String value = System.getProperty(SWITCH_PROP);
		return value == null ? "unset" : value.trim();
	}

	private static String token(String name) {
		return name.replaceAll("[^A-Za-z0-9]", "_");
	}

	private static String hex(long value) {
		return String.format("%016x", value);
	}

	private static String sanitize(String name) {
		return name.replaceAll("[^A-Za-z0-9._-]", "_");
	}

	private void returnGap(List<String> lines, Path manifest, String reason) throws Exception {
		lines.add("GAP " + reason);
		write(manifest, lines, false, "stage=A gap=" + reason);
		throw new IllegalStateException("LS7-M2 payload gap: " + reason);
	}

	private static void write(Path path, List<String> lines, boolean pass, String detail)
			throws Exception {
		try (BufferedWriter out = Files.newBufferedWriter(path, StandardCharsets.UTF_8)) {
			for (String line : lines) {
				out.write(line);
				out.write('\n');
			}
			out.write("RESULT: " + (pass ? "PASS" : "FAIL") + " " + detail + " manifest=" +
				path.getFileName() + "\n");
		}
	}
}
