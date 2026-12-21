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
// LS-8 M2: per-run liveness counters for the relocation wiring (design §4.1 M2).
//
// Usage (headless post script, read-only):
//   RelocationWiringCounters.java <output-dir>
//
// Writes <output-dir>/<program>.wiring-counts.txt and echoes the same lines:
//   * WIRING-COUNTS  the LS-8 M2 scope-A counters the adapter itself can see
//                    (rowWrites / reads / nativeDecodes / javaDecodes)
//   * DB-COUNTERS    the db-package counters used only for the C2 invariants
//                    (fallbackWarnings=0). They are NOT domain-attributed: M2
//                    does not claim maintenanceWrites / fallbackWarnings as its
//                    own counters, and does not report them as zero when absent.
//   * SCRIPT         elapsed time and program identity
//
// Run it in the same JVM as the payload write or the read trace so the numbers
// belong to that pass: a separate headless invocation starts from zero.

import java.io.BufferedWriter;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;

import db.NativeIndexFieldIterator;
import ghidra.app.script.GhidraScript;
import ghidra.program.database.reloc.RelocationManager;

public class RelocationWiringCounters extends GhidraScript {

	@Override
	public void run() throws Exception {
		String[] args = getScriptArgs();
		if (args.length != 1) {
			throw new IllegalArgumentException(
				"usage: RelocationWiringCounters.java <output-dir>");
		}
		Path outDir = Paths.get(args[0]).toAbsolutePath();
		Files.createDirectories(outDir);
		Path outFile = outDir.resolve(safeName(currentProgram.getName()) + ".wiring-counts.txt");
		long started = System.nanoTime();

		try (BufferedWriter out = Files.newBufferedWriter(outFile, StandardCharsets.UTF_8)) {
			line(out, "WIRING-COUNTS " + RelocationManager.nativeRowWiringCounts());
			line(out, "DB-COUNTERS servedRows=" + NativeIndexFieldIterator.servedRows() +
				" pointQueries=" + NativeIndexFieldIterator.pointQueries() +
				" maintenanceWrites=" + NativeIndexFieldIterator.maintenanceWrites() +
				" unsupportedIterators=" + NativeIndexFieldIterator.unsupportedIterators() +
				" fallbackWarnings=" + NativeIndexFieldIterator.fallbackWarnings());
			line(out, "SCRIPT elapsedSeconds=" +
				String.format(java.util.Locale.ROOT, "%.3f", (System.nanoTime() - started) / 1e9) +
				" program=" + currentProgram.getName());
		}
	}

	private void line(BufferedWriter out, String text) throws Exception {
		out.write(text);
		out.write('\n');
		println(text);
	}

	private static String safeName(String name) {
		return name.replaceAll("[^A-Za-z0-9._-]", "_");
	}
}
