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
// LS-7 M1 additional invariants (design section 4.2 last paragraph and criterion 4):
//
//   "`Ref Data` NULL rows must sit on the side that has the matching dynamic table;
//    a non-NULL `Ref Data` row must NOT have a same-named dynamic table. The criterion
//    is the two legs' shape counts agreeing, not a row count alone."
//   "`FROM REFS` / `TO REFS` keys are AddressMap address keys (K1); a big-list row key
//    is `table.getMaxKey()+1` (K2)."
//
// Shape counts are read here, once, and compared byte for byte between the two legs by
// the runner (`COUNTERS` and `RESULT` are excluded from that comparison: they carry
// native-only counters, see DA230's accounting rule). Read only, no writes.
//
// Keys are bit patterns, not signed quantities. A dynamic table is named
// `BigRefList_`/`FromBigRefList_` + `Long.toHexString(mainRowKey)`, so
// `FromBigRefList_fffffffffffffffe` is the partner of the main row keyed -2 (the
// `Address.EXT_FROM_ADDRESS` row). Pairing is therefore existence + equality on the bit
// pattern, and "no key" is an explicit absence (`null`): no `key >= 0` test and no `-1`
// sentinel (design section 4.4.8).
//
// Usage (headless post script):
//   ReferencesInvariantProbe.java <table> [<table> ...]
// The list is the runner's `dbdump --list` derivation, so an absent family is reported
// `absent=1` instead of being silently skipped.
//
// Prints:
//   COUNTERS ...
//   FORM table=FROM_REFS rows=.. null=.. zero=.. nonnull=.. paired=.. orphanNull=.. leaked=.. family=FromBigRefList_
//   LEAK table=.. k=.. name=..        (first three, when the invariant is violated)
//   ORPHAN table=.. k=.. name=..      (first three)
//   DYN name=.. rows=.. first=.. last=.. gaps=.. pairedNullRows=.. orphan=..
//   DYNFAMILY prefix=.. registered=..
//   K1 table=.. rows=.. mapped=.. unmapped=.. roundtripMismatch=..
//   K2 table=.. rows=.. first=.. last=.. dense=..
//   RESULT: PASS|FAIL ...

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

import db.DBHandle;
import db.DBRecord;
import db.NativeIndexFieldIterator;
import db.RecordIterator;
import db.Schema;
import db.Table;
import ghidra.app.script.GhidraScript;
import ghidra.program.database.ProgramDB;
import ghidra.program.database.map.AddressMap;
import ghidra.program.model.address.Address;

public class ReferencesInvariantProbe extends GhidraScript {

	private static final String FROM_TABLE = "FROM REFS";
	private static final String TO_TABLE = "TO REFS";
	// Two explicit prefixes, never a `contains("BigRefList")` match (design §6).
	private static final String TO_PREFIX = "BigRefList_";
	private static final String FROM_PREFIX = "FromBigRefList_";

	@Override
	public void run() throws Exception {
		List<String> names = new ArrayList<>();
		for (String arg : getScriptArgs()) {
			String name = arg.trim();
			if (!name.isEmpty()) {
				names.add(name);
			}
		}
		DBHandle handle = ((ProgramDB) currentProgram).getDBHandle();
		AddressMap addrMap = ((ProgramDB) currentProgram).getAddressMap();

		println("COUNTERS fallbackWarnings=" + NativeIndexFieldIterator.fallbackWarnings() +
			" servedRows=" + NativeIndexFieldIterator.servedRows() +
			" pointQueries=" + NativeIndexFieldIterator.pointQueries() +
			" maintenanceWrites=" + NativeIndexFieldIterator.maintenanceWrites() +
			" unsupportedIterators=" + NativeIndexFieldIterator.unsupportedIterators() +
			" source=NativeIndexFieldIterator(global,not-domain-attributed)");

		Map<String, Table> registered = new HashMap<>();
		for (String name : names) {
			Table table = handle.getTable(name);
			if (table != null) {
				registered.put(name, table);
			}
		}

		long orphanNullTotal = 0;
		long leakedTotal = 0;
		long unmappedTotal = 0;

		for (String side : new String[] { FROM_TABLE, TO_TABLE }) {
			Table table = registered.get(side);
			String family = side.equals(FROM_TABLE) ? FROM_PREFIX : TO_PREFIX;
			String tok = token(side);
			if (table == null) {
				println("FORM table=" + tok + " present=0 family=" + family);
				continue;
			}
			Schema schema = table.getSchema();
			int refDataCol = indexOf(schema.getFieldNames(), "Ref Data");
			long rows = 0;
			long nulls = 0;
			long zeros = 0;
			long nonnull = 0;
			long paired = 0;
			long orphanNull = 0;
			long leaked = 0;
			int reportedLeak = 0;
			int reportedOrphan = 0;
			RecordIterator it = table.iterator();
			while (it.hasNext()) {
				DBRecord record = it.next();
				long key = record.getKey();
				rows++;
				byte[] blob = refDataCol < 0 ? null : record.getBinaryData(refDataCol);
				String expected = family + Long.toHexString(key);
				boolean present = registered.containsKey(expected);
				if (blob == null) {
					nulls++;
					if (present) {
						paired++;
					}
					else {
						orphanNull++;
						if (reportedOrphan < 3) {
							println("ORPHAN table=" + tok + " k=" + hex(key) + " name=" + expected);
							reportedOrphan++;
						}
					}
				}
				else {
					if (blob.length == 0) {
						zeros++;
					}
					nonnull++;
					// A converted list can only be mid-window in a live writer; at rest the
					// sentinel and the dynamic table are exclusive.
					if (present) {
						leaked++;
						if (reportedLeak < 3) {
							println("LEAK table=" + tok + " k=" + hex(key) + " name=" + expected);
							reportedLeak++;
						}
					}
				}
			}
			orphanNullTotal += orphanNull;
			leakedTotal += leaked;
			println("FORM table=" + tok + " present=1 rows=" + rows + " null=" + nulls +
				" zero=" + zeros + " nonnull=" + nonnull + " paired=" + paired +
				" orphanNull=" + orphanNull + " leaked=" + leaked + " family=" + family);

			// K1: the row key must be an AddressMap key (address long), not a record number
			// the kernel allocated for itself.
			long mapped = 0;
			long unmapped = 0;
			long mismatch = 0;
			RecordIterator keys = table.iterator();
			while (keys.hasNext()) {
				long key = keys.next().getKey();
				try {
					Address address = addrMap.decodeAddress(key);
					long again = addrMap.getKey(address, false);
					if (again == key) {
						mapped++;
					}
					else {
						mismatch++;
					}
				}
				catch (RuntimeException e) {
					unmapped++;
				}
			}
			unmappedTotal += unmapped;
			println("K1 table=" + tok + " rows=" + rows + " mapped=" + mapped +
				" unmapped=" + unmapped + " roundtripMismatch=" + mismatch);
		}

		// Dynamic-table side: every registered name must be the partner of exactly one
		// NULL-sentinel main row, and K2 says its keys are maxKey+1 allocations (dense).
		for (String name : names) {
			Table table = registered.get(name);
			if (table == null || !(name.startsWith(TO_PREFIX) || name.startsWith(FROM_PREFIX))) {
				continue;
			}
			boolean fromSide = name.startsWith(FROM_PREFIX);
			String suffix = name.substring((fromSide ? FROM_PREFIX : TO_PREFIX).length());
			// null = "this name carries no key"; never -1 (design section 4.4.8).
			Long partnerKey = parseHexKey(suffix);
			long rows = 0;
			Long first = null;
			Long last = null;
			long gaps = 0;
			Long previous = null;
			RecordIterator it = table.iterator();
			while (it.hasNext()) {
				long key = it.next().getKey();
				if (first == null) {
					first = Long.valueOf(key);
				}
				if (previous != null && key != previous.longValue() + 1) {
					gaps++;
				}
				previous = Long.valueOf(key);
				last = Long.valueOf(key);
				rows++;
			}
			Table partner = registered.get(fromSide ? FROM_TABLE : TO_TABLE);
			long pairedNullRows = 0;
			if (partner != null && partnerKey != null) {
				// Existence + equality on the bit pattern, not a sign test: the suffix is
				// `Long.toHexString(key)`, so key -2 legitimately pairs with
				// `..._fffffffffffffffe` (design sections 4.4.7/4.4.8).
				long key = partnerKey.longValue();
				if (Long.toHexString(key).equals(suffix)) {
					DBRecord record = partner.getRecord(key);
					int refDataCol =
						indexOf(partner.getSchema().getFieldNames(), "Ref Data");
					if (record != null && record.getKey() == key && refDataCol >= 0 &&
						record.getBinaryData(refDataCol) == null) {
						pairedNullRows = 1;
					}
				}
			}
			println("DYN name=" + name + " rows=" + rows + " first=" + render(first) +
				" last=" + render(last) + " gaps=" + gaps + " pairedNullRows=" + pairedNullRows +
				" orphan=" + (pairedNullRows == 1 ? 0 : 1));
			println("K2 table=" + name + " rows=" + rows + " first=" + render(first) +
				" last=" + render(last) + " dense=" +
				((rows == 0 || (last.longValue() - first.longValue() + 1) == rows) ? 1 : 0));
		}

		int toRegistered = 0;
		int fromRegistered = 0;
		for (String name : registered.keySet()) {
			if (name.startsWith(FROM_PREFIX)) {
				fromRegistered++;
			}
			else if (name.startsWith(TO_PREFIX)) {
				toRegistered++;
			}
		}
		println("DYNFAMILY prefix=" + TO_PREFIX + " registered=" + toRegistered +
			" absent=" + (toRegistered == 0 ? 1 : 0));
		// Not seen in either corpus so far; absent is recorded as "does not exist", never
		// as a zero-row equivalence pass (design §2.3).
		println("DYNFAMILY prefix=" + FROM_PREFIX + " registered=" + fromRegistered +
			" absent=" + (fromRegistered == 0 ? 1 : 0));

		boolean pass = orphanNullTotal == 0 && leakedTotal == 0 && unmappedTotal == 0;
		println("RESULT: " + (pass ? "PASS" : "FAIL") + " orphanNull=" + orphanNullTotal +
			" leaked=" + leakedTotal + " k1Unmapped=" + unmappedTotal +
			" fallbackWarnings=" + NativeIndexFieldIterator.fallbackWarnings());
	}

	/**
	 * The suffix of a dynamic table name is the hex bit pattern of the main row key
	 * ({@code BigRefListV0.getTableName()}). Returns {@code null} when the suffix is not a
	 * key, so "no key" is an explicit absence instead of a value a sign test must interpret
	 * (design section 4.4.8).
	 */
	private static Long parseHexKey(String suffix) {
		try {
			return Long.valueOf(Long.parseUnsignedLong(suffix, 16));
		}
		catch (NumberFormatException e) {
			return null;
		}
	}

	// Column ordinal marker only: column indexes are never negative, so -1 cannot collide
	// with a column. Key-level absence never uses -1 (design section 4.4.8).
	private static int indexOf(String[] names, String wanted) {
		for (int i = 0; i < names.length; i++) {
			if (names[i].equals(wanted)) {
				return i;
			}
		}
		return -1;
	}

	private static String token(String tableName) {
		return tableName.replaceAll("[^A-Za-z0-9]", "_");
	}

	// A key prints as the 16 hex digits of its bit pattern, never by sign: -2 is
	// fffffffffffffffe, and ffffffffffffffff is a legal key.
	private static String hex(long value) {
		return String.format("%016x", value);
	}

	// An absent bound prints as "-". A real key always prints 16 hex digits, so the two
	// cannot be confused, and no -1 sentinel is written for it.
	private static String render(Long value) {
		return value == null ? "-" : hex(value.longValue());
	}
}
