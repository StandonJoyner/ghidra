# LS-5d M0/M1 ① digest pair + C2(b) — node

- tag: `node` (leg view: `native`)
- program: `node.exe`
- status: **PASS**
- provisional: **YES** — §2.5 #0 prerequisite is not yet registered as satisfied in design §2.5/§5.5; ⑤ artifact had #0 dbdump readings but ① closure still awaits owner/ledger registration
- timestamp_utc: 2026-12-23T18:53:35Z
- source-project: `/home/runner/work/ghidra/ghidra/build/ls5d-m0/source/proj-node`
- database: `/home/runner/work/ghidra/ghidra/build/ls5d-m0/source/proj-node/ls5d.rep/idata/00/~00000000.db/db.1.gbf`
- db-sha256: `12f1b82ac61f9494ef7d96f7258131752afd618def27790e3dd4037e650599ce`
- db-bytes: 687702016
- corpus: `/home/runner/work/ghidra/ghidra/build/ls5d-m0/corpus/node.exe` (87428936 B / `f691be7921d1e32d13307f3ed4ef16958d2ea36b69586c5a51043cbd220ca825`)
- persistent store target: `/home/trae/ls5d-m0-evidence/20261224-node/node/store/db.1.gbf`
- artifact staged store: `/home/runner/work/ghidra/ghidra/build/ls5d-m0/artifact/node/store/db.1.gbf`

## Scripts and binaries

- oracle scripts: `TableDigest.java` = `a17e24380677ae78abc86c27a91e702c2a8ba63601dc0455852525b1db0e2dd1`, `TableRawDigest.java` = `2d646dd9c42489579f0d69f164b6710a9b4e9cca06229f08ab58d11d5f269a3e`; unchanged since `2dca2708` = **yes**
- tested binaries: `libghidra_native.so` = `a0e35f15aaf9b628bf78846d9aaf955a1c2acc86db9efd87173708e918e70ba8`, `DB.jar` = `6f5387c7511b22bdb2b30f138efdeb709b74d3e053483b48b4f98f5b8fffa65e`, `dbdump` = `e5ad51259f82b08dbdeceabab651cc3a58bf52060bb816b13f80b2221f96e326`
- temporary harness behavior: `SettingsIndexMultiset.java` compares unsigned-64 `AssociationID` (column 0) multiset from `Table.iterator()` (R3) against `Table.indexIterator(0, Long.MIN_VALUE, Long.MAX_VALUE, true)` (R4); FNV-1a 64 is computed over sorted 8-byte big-endian values. `ls5d_m0_measure.py` runs the Java oracle scripts and `dbdump` on the same DB, compares canonical hex16 FNV values, and records raw strings plus PAD-ONLY notes.

## `dbdump --list` raw lines

```
Default Settings	ver=1	root=32076	key=0x03	fields=3,1,3,4	rows=2	reader=ok
Default Settings Names	ver=1	root=32064	key=0x03	fields=4	rows=1	reader=ok
Instance Settings	ver=1	root=27120	key=0x03	fields=3,1,3,4	rows=122626	reader=ok
Instance Settings Names	ver=1	root=27111	key=0x03	fields=4	rows=1	reader=ok
Default Settings#0	ver=0	root=32075	key=0x33	fields=	rows=2	reader=ok
Instance Settings#0	ver=0	root=27144	key=0x33	fields=	rows=122626	reader=ok
```

## Two-leg digest comparison (same DB; canonical hex16; raw strings shown)

### MAIN

| table | matching | count | java keyfnv (raw) | rust keyfnv (raw) | java bodyfnv (raw) | rust bodyfnv (raw) | PAD-ONLY |
|---|---:|---:|---|---|---|---|---|
| `Default Settings` | MATCH | 2 | `88201eb960ff62b2` (`88201eb960ff62b2`) | `88201eb960ff62b2` (`88201eb960ff62b2`) | `1da274efee8465ea` (`1da274efee8465ea`) | `1da274efee8465ea` (`1da274efee8465ea`) | - |
| `Default Settings Names` | MATCH | 1 | `a8c7f732281a3812` (`a8c7f732281a3812`) | `a8c7f732281a3812` (`a8c7f732281a3812`) | `ade6ff3bbd0a55ba` (`ade6ff3bbd0a55ba`) | `ade6ff3bbd0a55ba` (`ade6ff3bbd0a55ba`) | - |
| `Instance Settings` | MATCH | 122626 | `578563073e233272` (`578563073e233272`) | `578563073e233272` (`578563073e233272`) | `1bc5ee42e64b5951` (`1bc5ee42e64b5951`) | `1bc5ee42e64b5951` (`1bc5ee42e64b5951`) | - |
| `Instance Settings Names` | MATCH | 1 | `a8c7f732281a3812` (`a8c7f732281a3812`) | `a8c7f732281a3812` (`a8c7f732281a3812`) | `72338b330af13583` (`72338b330af13583`) | `72338b330af13583` (`72338b330af13583`) | - |

### INDEX

| table | matching | count | java keyfnv (raw) | rust keyfnv (raw) | java bodyfnv (raw) | rust bodyfnv (raw) | PAD-ONLY |
|---|---:|---:|---|---|---|---|---|
| `Default Settings#0` | MATCH | 2 | `5757a8d7e22bdcd1` (`5757a8d7e22bdcd1`) | `5757a8d7e22bdcd1` (`5757a8d7e22bdcd1`) | `cbf29ce484222325` (`cbf29ce484222325`) | `cbf29ce484222325` (`cbf29ce484222325`) | - |
| `Instance Settings#0` | MATCH | 122626 | `8d5f4cefe6db7d72` (`8d5f4cefe6db7d72`) | `8d5f4cefe6db7d72` (`8d5f4cefe6db7d72`) | `cbf29ce484222325` (`cbf29ce484222325`) | `cbf29ce484222325` (`cbf29ce484222325`) | - |

## C2(a) count equality

```
C2A Default Settings list_main=2 list_index=2 digest_main=2 digest_index=2 MATCH=1
C2A Instance Settings list_main=122626 list_index=122626 digest_main=122626 digest_index=122626 MATCH=1
```

## C2(b) AssociationID multiset (R3 vs R4)

```
MULTISET Default Settings a_count=2 b_count=2 a_fnv=0c8d932fb3e41d1e b_fnv=0c8d932fb3e41d1e a_distinct=2 b_distinct=2 a_first=0500000000000006 a_last=0500000000000007 equal=1
MULTISET Instance Settings a_count=122626 b_count=122626 a_fnv=faec84924757c46d b_fnv=faec84924757c46d a_distinct=122626 b_distinct=122626 a_first=2000000000142ce4 a_last=20000000051827a0 equal=1
MULTISET-RESULT PASS tables=2 ok=2 absent=0 errors=0
```

## `#0` rerun readings

- `Default Settings#0`: list=Default Settings#0	ver=0	root=32075	key=0x33	fields=	rows=2	reader=ok; java=count=2 keyfnv=5757a8d7e22bdcd1 bodyfnv=cbf29ce484222325; rust=count=2 keyfnv=5757a8d7e22bdcd1 bodyfnv=cbf29ce484222325
- `Instance Settings#0`: list=Instance Settings#0	ver=0	root=27144	key=0x33	fields=	rows=122626	reader=ok; java=count=122626 keyfnv=8d5f4cefe6db7d72 bodyfnv=cbf29ce484222325; rust=count=122626 keyfnv=8d5f4cefe6db7d72 bodyfnv=cbf29ce484222325

## `dbdump --verify`

- main: oracle_kept=4 oracle_dropped=[] exit=0 result_pass=True
```
ORACLE warning: build/ls5d-m0/run/node-main-oracle.txt records no database provenance, so the digests are only comparable with the database they were produced from
VERIFY Default Settings PASS count=2
VERIFY Default Settings Names PASS count=1
VERIFY Instance Settings PASS count=122626
VERIFY Instance Settings Names PASS count=1
RESULT: PASS
```
- index: oracle_kept=2 oracle_dropped=[] exit=0 result_pass=True
```
ORACLE warning: build/ls5d-m0/run/node-index-oracle.txt records no database provenance, so the digests are only comparable with the database they were produced from
VERIFY Default Settings#0 PASS count=2
VERIFY Instance Settings#0 PASS count=122626
RESULT: PASS
```

## §2.5 / ① status

- §2.5 `#0` prerequisite check: ⑤ artifact run `51366546326` already contains post-LS-4-M1 `dbdump` readings for both `#0` tables (npp rows=22254/22254, node rows=2/122626; reader=ok; digests and verify PASS), but the design §2.5 row 1 and §5.5 item 3 still record the prerequisite/old `unsupported` snapshot as not yet registered. This run provides a fresh post-LS-4-M1 rerun for this corpus.
- trace (`LEG`/`TRACE-FNV`): explicitly out of scope for this round (owner ruling).
- ① still needs: (1) owner/ledger acceptance of the §2.5 `#0` prerequisite registration for both corpora; (2) this evidence (npp + node digest pair and C2(b)) landed in the slice ledger/PR. No other digest-pair segment remains in this round.

## Harness behavior (temporary; not committed)

- import: `analyzeHeadless <proj> ls5d -import <corpus> -analysisTimeoutPerFile 10800` (full analysis, same flags/build as ⑤);
- measurement: `dbdump --list`; Java `TableDigest.java` for present main tables; `TableRawDigest.java storedkeys` for present `#0` labels; `SettingsIndexMultiset.java` for C2(b); `dbdump --digest` for the same labels; `dbdump --verify` for main and index oracles (only count>0 present tables);
- comparison: 64-bit FNV values compared as canonical hex16; raw strings reported; leading-zero-only difference marked `PAD-ONLY`; `ABSENT` never folded to 0.
