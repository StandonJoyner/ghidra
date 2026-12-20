#!/usr/bin/env bash
# A12 second-corpus structural probe (scratch tooling; not a product gate).
#
# For every candidate in candidates.tsv it does exactly one thing:
#   download -> sha256/bytes -> (unzip the PE member) -> analyzeHeadless -import -noanalysis
#   -> dbdump --list -> per-candidate metrics rows.
#
# It does not analyze, does not touch docs/, does not write into tracked paths, and does
# not change any product switch default. Output is a single metrics.tsv plus one directory
# per candidate holding the raw evidence (download/import logs, full table list).
#
# usage:
#   probe.sh <root> <ghidra_home> <dbdump> [candidates.tsv] [id,id,...]
#
#   <root>        scratch root; downloads land in <root>/dl, projects in <root>/proj,
#                 results in <root>/out
#   <ghidra_home> distribution root (contains support/analyzeHeadless)
#   <dbdump>      no-JVM database reader (cargo build --release --bin dbdump)
#   [id,id,...]   optional subset of candidate ids
#
# exit: 0 = every requested candidate measured, 1 = at least one candidate failed
#       (failures are recorded in metrics.tsv with a status column; they never abort the run)

set -uo pipefail

ROOT=${1:?usage: probe.sh <root> <ghidra_home> <dbdump> [candidates.tsv] [ids]}
GHIDRA_HOME=${2:?usage: probe.sh <root> <ghidra_home> <dbdump> [candidates.tsv] [ids]}
DBDUMP=${3:?usage: probe.sh <root> <ghidra_home> <dbdump> [candidates.tsv] [ids]}
HERE=$(cd "$(dirname "$0")" && pwd)
CANDS=${4:-$HERE/candidates.tsv}
ONLY=${5:-}

DL="$ROOT/dl"
PROJ="$ROOT/proj"
OUT="$ROOT/out"
mkdir -p "$DL" "$PROJ" "$OUT"

[ -x "$GHIDRA_HOME/support/analyzeHeadless" ] || { echo "FATAL: $GHIDRA_HOME/support/analyzeHeadless not executable" >&2; exit 1; }
[ -x "$DBDUMP" ] || { echo "FATAL: $DBDUMP not executable" >&2; exit 1; }
[ -f "$CANDS" ] || { echo "FATAL: candidates file not found: $CANDS" >&2; exit 1; }

now_ms() { date +%s%3N; }

# rows of one table from dbdump --list output; "absent" when the table is not registered.
# Table names may contain spaces ("Comment History#0"), so match the line prefix instead of $1.
rowsof() {
	awk -v t="$1" '
		index($0, t "\t") == 1 {
			for (i = 2; i <= NF; i++) if ($i ~ /^rows=/) { split($i, a, "="); print a[2]; found = 1 }
		}
		END { if (!found) print "absent" }' "$2"
}

printf '%s\n' \
	'id	role	url	artifact_bytes	artifact_sha256	pe_name	pe_bytes	pe_sha256	download_ms	import_ms	gbf_bytes	tables	bigref_n	bigref_rows	bigref_refs_sum	relocations_rows	relocations0_rows	symbols0_rows	comment_history0_rows	status' \
	>"$OUT/metrics.tsv"

fail=0
while IFS=$'\t' read -r id url member role; do
	case "$id" in ''|'#'*) continue;; esac
	if [ -n "$ONLY" ]; then
		case ",$ONLY," in *",$id,"*) ;; *) continue;; esac
	fi

	dir="$OUT/$id"
	rm -rf "$dir"
	mkdir -p "$dir"
	artifact="$DL/$(basename "$url")"

	record() { # record <status>; fills the remaining columns from $dir
		local pe=$1 status=$2
		local pe_name pe_bytes pe_sha gbf_bytes tables bigref_n bigref_rows bigref_sum
		local reloc reloc0 sym0 ch0
		pe_name=$(basename "$pe" 2>/dev/null || echo "-")
		pe_bytes=$(stat -c %s "$pe" 2>/dev/null || echo 0)
		pe_sha=$(sha256sum "$pe" 2>/dev/null | cut -d' ' -f1)
		gbf_bytes=0
		if [ -s "$dir/gbf" ]; then gbf_bytes=$(stat -c %s "$(cat "$dir/gbf")"); fi
		if [ -s "$dir/list.txt" ]; then
			tables=$(grep -c 'reader=' "$dir/list.txt")
			bigref_n=$(awk '$1 ~ /^BigRefList_/ && $1 !~ /#0$/ {n++} END{print n+0}' "$dir/list.txt")
			bigref_rows=$(awk '$1 ~ /^BigRefList_/ && $1 !~ /#0$/ {for (i = 2; i <= NF; i++) if ($i ~ /^rows=/) {split($i, a, "="); print a[2]}}' "$dir/list.txt" | sort -rn | paste -sd, -)
			bigref_sum=$(awk '$1 ~ /^BigRefList_/ && $1 !~ /#0$/ {for (i = 2; i <= NF; i++) if ($i ~ /^rows=/) {split($i, a, "="); s += a[2]}} END{print s+0}' "$dir/list.txt")
			reloc=$(rowsof "Relocations" "$dir/list.txt")
			reloc0=$(rowsof "Relocations#0" "$dir/list.txt")
			sym0=$(rowsof "Symbols#0" "$dir/list.txt")
			ch0=$(rowsof "Comment History#0" "$dir/list.txt")
		else
			tables=0; bigref_n=0; bigref_rows="-"; bigref_sum=0
			reloc="-"; reloc0="-"; sym0="-"; ch0="-"
		fi
		printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' \
			"$id" "$role" "$url" "${artifact_bytes:-0}" "${artifact_sha:--}" \
			"$pe_name" "$pe_bytes" "${pe_sha:--}" "${dl_ms:-0}" "${import_ms:-0}" \
			"$gbf_bytes" "$tables" "$bigref_n" "${bigref_rows:--}" "$bigref_sum" \
			"$reloc" "$reloc0" "$sym0" "$ch0" "$status" >>"$OUT/metrics.tsv"
		[ "$status" = "ok" ] || fail=1
	}

	echo "== $id: $url"
	t0=$(now_ms)
	if [ -s "$artifact" ]; then
		# already fetched by an earlier pass of this same scratch root: keep the bytes, do not
		# re-time the download (metrics then say download_ms=0; the original timing stays in the
		# report and in the per-candidate download.log of that pass).
		echo "cached: $artifact ($(stat -c %s "$artifact") B)" >"$dir/download.log"
		dl_rc=0
		dl_ms=0
	else
		curl -fSL -C - --retry 3 --retry-delay 5 --connect-timeout 30 -o "$artifact" "$url" >"$dir/download.log" 2>&1
		dl_rc=$?
		dl_ms=$(( $(now_ms) - t0 ))
	fi
	if [ "$dl_rc" -ne 0 ]; then
		echo "  download FAILED rc=$dl_rc (see $dir/download.log)"
		artifact_bytes=0; artifact_sha=""; pe=$artifact; record "$artifact" "download_failed"
		{ echo "# download_failed rc=$dl_rc"; tail -5 "$dir/download.log"; } >>"$dir/download.log"
		continue
	fi
	artifact_bytes=$(stat -c %s "$artifact")
	artifact_sha=$(sha256sum "$artifact" | cut -d' ' -f1)
	echo "  $artifact_bytes B sha256=$artifact_sha (${dl_ms} ms)"

	pe=$artifact
	if [ "$member" != "-" ]; then
		mkdir -p "$dir/x"
		if ! unzip -o -j "$artifact" "$member" -d "$dir/x" >>"$dir/download.log" 2>&1; then
			echo "  extract FAILED: member $member not in archive"
			pe=$artifact; record "$pe" "extract_failed"
			continue
		fi
		pe=$(find "$dir/x" -maxdepth 1 -type f | head -1)
	fi

	rm -rf "$PROJ/$id"
	mkdir -p "$PROJ/$id"
	t0=$(now_ms)
	"$GHIDRA_HOME/support/analyzeHeadless" "$PROJ/$id" a12 -import "$pe" -noanalysis >"$dir/import.log" 2>&1
	imp_rc=$?
	import_ms=$(( $(now_ms) - t0 ))
	if [ "$imp_rc" -ne 0 ]; then
		echo "  import FAILED rc=$imp_rc (see $dir/import.log)"
		record "$pe" "import_failed"
		continue
	fi
	gbf=$(find "$PROJ/$id" -name 'db.*.gbf' | sort | tail -1)
	if [ -z "$gbf" ]; then
		echo "  import produced no db.*.gbf"
		record "$pe" "no_gbf"
		continue
	fi
	printf '%s\n' "$gbf" >"$dir/gbf"
	"$DBDUMP" "$gbf" --list >"$dir/list.txt" 2>"$dir/list.err.txt"
	list_rc=$?
	if [ "$list_rc" -ne 0 ]; then
		echo "  dbdump --list FAILED rc=$list_rc (see $dir/list.err.txt)"
		record "$pe" "list_failed"
		continue
	fi
	record "$pe" "ok"
	echo "  import ${import_ms} ms; tables=$(grep -c 'reader=' "$dir/list.txt"); bigreflist=$(awk '$1 ~ /^BigRefList_/ && $1 !~ /#0$/' "$dir/list.txt" | wc -l)"
done <"$CANDS"

echo
echo "metrics: $OUT/metrics.tsv"
column -t -s$'\t' "$OUT/metrics.tsv" 2>/dev/null || cat "$OUT/metrics.tsv"
exit "$fail"
