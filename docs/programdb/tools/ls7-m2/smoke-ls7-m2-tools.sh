#!/usr/bin/env bash
# Stub smoke test for run-ls7-references-writepair.sh.
#
# This environment has no JDK, no Gradle and no dbdump, so the runner's branches
# cannot be exercised against a real store. This harness replaces the three
# external programs (analyzeHeadless, dbdump, the native library) with stubs
# that emit exactly the contract shapes the runner parses, and asserts the exit
# code of every branch:
#
#   happy               0
#   env-gap             3
#   digest-diff         1
#   count-mismatch      1
#   counter-mismatch    1
#   verify-fail         1
#   fallback            1
#   missing-table       1
#
# The stubs are deliberately dumb: they read ls7-m2-expectations.json and emit
# the declared values, so this test proves the runner's failure paths and its
# prefix/suffix stripping, not the reference-domain semantics (that needs the
# real CI run). Nothing here writes to the repository.
#
# Usage: ./smoke-ls7-m2-tools.sh [work-dir]

set -u

TOOLS=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=${1:-$(mktemp -d /tmp/ls7-m2-smoke.XXXXXX)}
mkdir -p "$ROOT"
SPEC="$TOOLS/ls7-m2-expectations.json"
PROBE_SCRIPTS=$(cd "$TOOLS/../ls7-m1" && pwd)
TABLE_SCRIPTS=$(cd "$TOOLS/../../../../Ghidra/Framework/DB/ghidra_scripts" && pwd)

fail() { echo "SMOKE: FAIL $*" >&2; exit 1; }

[ -f "$SPEC" ] || fail "spec missing: $SPEC"
[ -f "$PROBE_SCRIPTS/ReferencesInvariantProbe.java" ] || fail "probe missing"
[ -f "$TABLE_SCRIPTS/TableDigest.java" ] || fail "TableDigest.java missing"

STUBS="$ROOT/stubs"
mkdir -p "$STUBS"

# ---------------------------------------------------------------- stub: headless
cat >"$STUBS/smoke-headless.py" <<'PY'
import json
import os
import sys

SPEC = json.load(open(os.environ['SMOKE_SPEC'], encoding='utf-8'))
MODEL = SPEC['model']
MODE = os.environ.get('SMOKE_MODE', 'happy')
PROJECT = os.environ.get('SMOKE_PROJECT', 'ls7-m1')
SRC_FROM = int(os.environ.get('SMOKE_SRC_FROM', '32870'))
SRC_TO = int(os.environ.get('SMOKE_SRC_TO', '18111'))
NAMES = {
    'main_from': 'FROM REFS',
    'main_to': 'TO REFS',
    'dyn_from_small': 'FromBigRefList_1000',
    'dyn_from_1700': 'FromBigRefList_2000',
    'dyn_from_1701': 'FromBigRefList_3000',
    'dyn_to_big': 'BigRefList_4000',
    'dyn_neg': 'FromBigRefList_fffffffffffffffe',
}
CORPUS_DYN = 'BigRefList_20000000003fcfa0'

args = sys.argv[1:]
project = args[0]
program = 'program'
posts = []
i = 1
while i < len(args):
    arg = args[i]
    if arg == '-process':
        program = args[i + 1]
        i += 2
    elif arg == '-postScript':
        script = args[i + 1]
        i += 2
        rest = []
        while i < len(args) and not args[i].startswith('-'):
            rest.append(args[i])
            i += 1
        posts.append((script, rest))
    elif arg in ('-scriptPath', '-loader', '-import'):
        i += 2
    else:
        i += 1

native = '-Dghidra.db.nativeReferenceRowCodec.enabled=true' in os.environ.get(
    'GHIDRA_JAVA_OPTIONS', '')
switch = 'true' if native else 'false'

dbdir = os.path.join(project, PROJECT + '.rep', 'idata', '00', '~00000000.db')
os.makedirs(dbdir, exist_ok=True)
model_path = os.path.join(dbdir, '.smoke-model.json')
gbf = os.path.join(dbdir, '00000000.gbf')
with open(gbf, 'ab') as handle:
    handle.write(b'LS7M2SMOKE')

model = json.load(open(model_path, encoding='utf-8')) if os.path.isfile(model_path) else {
    'tables': {'FROM REFS': SRC_FROM, 'TO REFS': SRC_TO, CORPUS_DYN: 1707,
               CORPUS_DYN + '#0': 1707},
}


def save():
    with open(model_path, 'w', encoding='utf-8') as handle:
        json.dump(model, handle, indent=1, sort_keys=True)


def emit(script, line):
    print('INFO  %s.java> %s (GhidraScript)' % (script, line))
    sys.stdout.flush()


def out(path, rows):
    with open(path, 'w', encoding='utf-8') as handle:
        handle.write('\n'.join(rows) + '\n')


def stage_a(script, target):
    # Fixture truth, npp-shaped: the source store already carries one reference
    # from Address.EXT_FROM_ADDRESS in a blob, so the -2 row pre-exists.
    real_refs = 1
    real_present = 1
    claimed_refs = 0 if MODE == 'neg-baseline' else real_refs
    claimed_present = 0 if MODE == 'from-delta' else real_present
    neg_total = real_refs + MODEL['neg_key_appended_refs']
    row_new = 1 if claimed_present == 0 else 0
    measured_from = MODEL['stage_a_from_rows_fixed']
    from_rows = SRC_FROM + measured_from
    # `acct-only` perturbs the accounting bookkeeping on its own: the store is
    # correct (so criterion 4 still holds) but the reported TO delta misses the
    # modelled 6802. Anchors and table shape stay correct, so only the accounting
    # layer may go red.
    acct_ok = MODE != 'acct-only'
    reported_to_delta = MODEL['stage_a_to_rows_fixed'] - (0 if acct_ok else 1)
    to_rows = SRC_TO + MODEL['stage_a_to_rows_fixed']
    tables = model['tables']
    tables['FROM REFS'] = from_rows
    tables['TO REFS'] = to_rows
    for slot, rows in (('dyn_from_1700', 1700), ('dyn_from_1701', 1701),
                       ('dyn_to_big', 1700)):
        tables[NAMES[slot]] = rows
        tables[NAMES[slot] + '#0'] = rows
    tables[NAMES['dyn_neg']] = neg_total
    tables[NAMES['dyn_neg'] + '#0'] = neg_total
    save()

    rows = ['STAGE name=A block=%s base=%s size=%s threshold=%d switch=false'
            % (SPEC['scratch']['block'], SPEC['scratch']['base'], SPEC['scratch']['size'],
               SPEC['scratch']['threshold']),
            'BASE table=FROM_REFS rows=%d' % SRC_FROM,
            'BASE table=TO_REFS rows=%d' % SRC_TO,
            'BASE key=fffffffffffffffe present=%d refs=%d blob=1 dynRows=ABSENT rowNew=%d'
            % (claimed_present, claimed_refs, 1 if claimed_present == 0 else 0)]

    boundary = [('dyn_from_small', 1699, 0), ('dyn_from_1700', 1700, 1),
                ('dyn_from_1701', 1701, 1), ('dyn_to_big', 1700, 1),
                ('dyn_neg', neg_total, 1)]
    for slot, refs, converted in boundary:
        name = NAMES[slot]
        if converted:
            rows.append('BOUNDARY slot=%s refs=%d threshold=%d converted=1 table=PRESENT '
                        'rows=%d mainRow=PRESENT mainRowNull=1 mainRowRefs=%d name=%s'
                        % (slot, refs, SPEC['scratch']['threshold'], refs, refs, name))
        else:
            rows.append('BOUNDARY slot=%s refs=%d threshold=1700 converted=0 table=ABSENT '
                        'mainRow=PRESENT mainRowNull=0 mainRowRefs=%d name=%s'
                        % (slot, refs, refs, name))

    # Anchors come before the accounting, as in the payload: ACCT reports what the
    # anchor pass concluded, so a wrong-direction read must show up in both.
    anchors_ok = True
    for slot, refs, direction in (('dyn_from_small', 1699, 'from'), ('dyn_from_1700', 1700, 'from'),
                                  ('dyn_from_1701', 1701, 'from'), ('dyn_to_big', 1700, 'to'),
                                  ('move', 1, 'from')):
        if slot == 'dyn_to_big' and MODE == 'to-anchor-from':
            # Reproduces the fourth tool defect: a to-side slot counted with
            # getReferencesFrom() reads 0 although 1700 references point at T_BIG.
            rows.append('ANCHOR slot=%s addr=7100%04x dir=from refs=0 expected=%d match=0'
                        % (slot, refs, refs))
            anchors_ok = False
            continue
        rows.append('ANCHOR slot=%s addr=7100%04x dir=%s refs=%d expected=%d match=1'
                    % (slot, refs, direction, refs, refs))
    rows.append('MERGE slot=to_side_froms n=%d eachRefs=1 mismatches=0 firstBad=-1'
                % MODEL['to_side_froms'])

    rows.append('AFTER-A table=FROM_REFS rows=%d delta=%d model=%d match=%d'
                % (from_rows, measured_from,
                   MODEL['stage_a_from_rows_fixed'] + row_new,
                   1 if measured_from == MODEL['stage_a_from_rows_fixed'] + row_new else 0))
    rows.append('AFTER-A table=TO_REFS rows=%d delta=%d model=%d match=%d'
                % (to_rows, reported_to_delta, MODEL['stage_a_to_rows_fixed'],
                   1 if reported_to_delta == MODEL['stage_a_to_rows_fixed'] else 0))
    model_from = MODEL['stage_a_from_rows_fixed'] + row_new
    rows.append('ACCT from_delta=%d from_model=%d to_delta=%d to_model=%d negRowNew=%d '
                'acctMatches=%d'
                % (measured_from, model_from, reported_to_delta,
                   MODEL['stage_a_to_rows_fixed'], row_new,
                   1 if acct_ok and measured_from == model_from else 0))

    indices_ok = True
    for slot in ('dyn_from_small', 'dyn_from_1700', 'dyn_from_1701', 'dyn_to_big', 'dyn_neg'):
        name = NAMES[slot]
        present = 0 if slot == 'dyn_from_small' else 1
        if slot == 'dyn_neg' and MODE == 'idx-absent':
            rows.append('IDX slot=idx_neg table=%s#? state=ABSENT expectPresent=1' % name)
            indices_ok = False
            continue
        if not present:
            rows.append('IDX slot=idx_%s table=%s#? state=ABSENT expectPresent=0'
                        % (slot[4:], name))
            continue
        value = tables[name]
        if slot == 'dyn_to_big' and MODE == 'shape-only':
            # Index sibling exists but is one entry short: the table form is wrong
            # while every reference anchor and both main-row deltas stay correct.
            rows.append('IDX slot=idx_%s state=PRESENT table=%s#0 columns=0 entries=%d rows=%d '
                        'paired=0 expectPresent=1' % (slot[4:], name, value - 1, value))
            indices_ok = False
            continue
        rows.append('IDX slot=idx_%s state=PRESENT table=%s#0 columns=0 entries=%d rows=%d '
                    'paired=1 expectPresent=1' % (slot[4:], name, value, value))

    for slot in ('dyn_from_1700', 'dyn_from_1701', 'dyn_to_big'):
        rows.append('CONSTRUCTED slot=%s name=%s' % (slot, NAMES[slot]))
        rows.append('CONSTRUCTED slot=%s name=%s#0' % (slot, NAMES[slot]))
    if real_present:
        rows.append('PREEXISTING slot=dyn_neg name=%s rowsBefore=%d'
                    % (NAMES['dyn_neg'], neg_total))
    else:
        rows.append('CONSTRUCTED slot=dyn_neg name=%s' % NAMES['dyn_neg'])
        rows.append('CONSTRUCTED slot=dyn_neg name=%s#0' % NAMES['dyn_neg'])
    rows.append('DYNKEY slot=dyn_neg state=PRESENT rows=%d first=0000000000000000 '
                'last=%016x' % (neg_total, neg_total))
    rows.append('DYNKEY slot=dyn_from_1701 state=PRESENT rows=1701 first=0000000000000000 '
                'last=00000000000006a4')
    rows.append('WIRING stage=A switch=false counters rowWrites=0 rowDeletes=0 rowReads=0 '
                'nativeDecodes=0 javaDecodes=0 writeRefused=0 deleteRefused=0')
    rows.append('WIRING stage=A globals fallbackWarnings=0 unsupportedIterators=1')
    rows.append('ZERO stage=A sevenCountersAllZero=true')
    # One flag per layer, exactly as the payload prints them. A single shared
    # boolean would make one injected defect trip two of the three CHECK lines.
    rows.append('SHAPE stage=A anchorMatches=%s acctMatches=%s shapeMatches=%s '
                'indicesPaired=%s mergeMatches=true'
                % ('true' if anchors_ok else 'false',
                   'true' if acct_ok and measured_from == model_from else 'false',
                   'true' if indices_ok else 'false',
                   'true' if indices_ok else 'false'))
    for row in rows:
        emit(script, row)
    out(os.path.join(target, program + '.stage-a-manifest.txt'),
        rows + ['RESULT: PASS stage=A manifest=%s.stage-a-manifest.txt' % program])


def stage_b(script, target):
    tables = model['tables']
    tables['FROM REFS'] = tables['FROM REFS'] + MODEL['stage_b_from_rows_delta']
    tables['TO REFS'] = tables['TO REFS'] + MODEL['stage_b_to_rows_delta']
    for slot in ('dyn_from_1700', 'dyn_from_1701'):
        tables.pop(NAMES[slot], None)
        tables.pop(NAMES[slot] + '#0', None)
    save()
    rows = ['STAGE name=B switch=%s' % switch]
    for step in SPEC['steps']:
        writes = step['writes'] if native else 0
        deletes = step['deletes'] if native else 0
        if MODE == 'counter-mismatch' and native and step['id'] == 'B5':
            writes += 1
        extra = ''
        if step['id'] == 'B6':
            uniform = step['uniform'] if native else {
                'n': step['uniform']['n'], 'stepWrites': 0, 'stepDeletes': 0,
                'lastWrites': 0, 'lastDeletes': 0}
            extra = ('n=%d uniform=true stepWrites=%d stepDeletes=%d lastWrites=%d '
                     'lastDeletes=%d' % (uniform['n'], uniform['stepWrites'],
                                         uniform['stepDeletes'], uniform['lastWrites'],
                                         uniform['lastDeletes']))
            rows.append('UNIFORM id=B6 ' + extra)
        rows.append('STEP id=%s op=%s api=%s writes=%d deletes=%d rowReads=%d nativeDecodes=%d '
                    'javaDecodes=0 writeRefused=0 deleteRefused=0%s'
                    % (step['id'], step['op'], step['api'], writes, deletes,
                       7 if native else 0, 120 if native else 0,
                       '' if not extra else ' ' + extra))
    fallback = 1 if (MODE == 'fallback' and native) else 0
    total_writes = (SPEC['totals']['writes'] +
                    (1 if MODE == 'counter-mismatch' and native else 0)) if native else 0
    total_deletes = SPEC['totals']['deletes'] if native else 0
    rows.append('TOTAL rowWrites=%d rowDeletes=%d rowReads=%d nativeDecodes=%d javaDecodes=0 '
                'writeRefused=0 deleteRefused=0'
                % (total_writes, total_deletes, 41 if native else 0,
                   240 if native else 0))
    rows.append('AFTER-COMMIT rowWrites=%d rowDeletes=%d rowReads=%d nativeDecodes=%d '
                'javaDecodes=0 writeRefused=0 deleteRefused=0'
                % (total_writes, total_deletes, 41 if native else 0,
                   240 if native else 0))
    rows.append('AFTER-COMMIT same=true')
    rows.append('REFUSE-COUNT writeRefused=0 deleteRefused=0')
    rows.append('WIRING stage=B switch=%s counters rowWrites=%d rowDeletes=%d rowReads=%d '
                'nativeDecodes=%d javaDecodes=0 writeRefused=0 deleteRefused=0'
                % (switch, total_writes, total_deletes, 41 if native else 0,
                   240 if native else 0))
    rows.append('WIRING stage=B globals fallbackWarnings=%d unsupportedIterators=1'
                % fallback)
    for row in rows:
        emit(script, row)
    out(os.path.join(target, program + '.stage-b-manifest.txt'),
        rows + ['RESULT: PASS stage=B manifest=%s.stage-b-manifest.txt' % program])


def stage_c(script, target):
    tables = model['tables']
    rows = ['STAGE name=C switch=%s' % switch]
    for slot in ('main_from', 'main_to', 'dyn_from_small', 'dyn_from_1700',
                 'dyn_from_1701', 'dyn_to_big', 'dyn_neg'):
        name = NAMES[slot]
        present = name in tables
        state = 'PRESENT' if present else 'ABSENT'
        extra = ''
        if present:
            value = tables[name]
            if MODE == 'count-mismatch' and native and slot == 'dyn_to_big':
                value -= 1
            extra = ' rows=%d' % value
        if MODE == 'missing-table' and native and slot == 'dyn_neg':
            state = 'ABSENT'
            extra = ''
        rows.append('COUNT slot=%s kind=main state=%s%s name=%s'
                    % (slot, state, extra, name))
    for slot in ('dyn_from_small', 'dyn_from_1700', 'dyn_from_1701', 'dyn_to_big',
                 'dyn_neg'):
        name = NAMES[slot] + '#0'
        main_name = NAMES[slot]
        present = name in tables
        state = 'PRESENT' if present else 'ABSENT'
        extra = ''
        if present:
            extra = ' rows=%d mainRows=%d columns=0' % (tables[name], tables[main_name])
        if MODE == 'missing-table' and native and slot == 'dyn_neg':
            state = 'ABSENT'
            extra = ''
        if MODE == 'idx-absent' and slot == 'dyn_neg':
            state = 'ABSENT'
            extra = ''
        rows.append('COUNT slot=idx_%s kind=index state=%s%s name=%s'
                    % (slot[4:], state, extra, name))
    rows.append('DYNKEY slot=dyn_neg state=PRESENT rows=%d first=0000000000000000 '
                'last=%016x' % (tables.get(NAMES['dyn_neg'], 0),
                                tables.get(NAMES['dyn_neg'], 0)))
    rows.append('DYNKEY slot=dyn_to_big state=PRESENT rows=1700 first=0000000000000000 '
                'last=00000000000006a3')
    rows.append('REFDATA main_from=null=1,blob=1703 main_to=null=2,blob=3401')
    for row in rows:
        emit(script, row)
    out(os.path.join(target, program + '.stage-c-manifest.txt'),
        rows + ['RESULT: PASS stage=C manifest=%s.stage-c-manifest.txt' % program])


def digest(script, names):
    for name in names:
        rows = model['tables'].get(name)
        if rows is None:
            emit(script, 'DIGEST %s missing=1' % name)
            continue
        body = '%016x' % (0x1000000000000000 + rows)
        if MODE == 'digest-diff' and native and name == NAMES['dyn_to_big']:
            body = '%016x' % (0x2000000000000000 + rows)
        emit(script, 'DIGEST %s count=%d keyfnv=%016x bodyfnv=%s'
             % (name, rows, 0x0f0f0f0f00000000 + len(name), body))


def raw_digest(script, names):
    for name in names:
        rows = model['tables'].get(name + '#0')
        if rows is None:
            emit(script, 'ABSENT %s' % name)
            continue
        emit(script, 'DIGEST %s#0 count=%d keyfnv=%016x bodyfnv=0000000000000000'
             % (name, rows, 0xabc0000000000000 + rows))
    emit(script, 'RESULT: PASS errors=0 absent=0')


def probe(script, names):
    emit(script, 'COUNTERS fallbackWarnings=0 servedRows=0 pointQueries=0 '
                'maintenanceWrites=0 unsupportedIterators=1 '
                'source=NativeIndexFieldIterator(global,not-domain-attributed)')
    for table, family in (('FROM REFS', 'FromBigRefList_'), ('TO REFS', 'BigRefList_')):
        rows = model['tables'].get(table, 0)
        emit(script, 'FORM table=%s present=1 rows=%d null=1 zero=0 nonnull=%d paired=1 '
                     'orphanNull=0 leaked=0 family=%s'
             % (table.replace(' ', '_'), rows, rows - 1, family))
        emit(script, 'K1 table=%s rows=%d mapped=%d unmapped=0 roundtripMismatch=0'
             % (table.replace(' ', '_'), rows, rows))
    for slot in ('dyn_from_1700', 'dyn_from_1701', 'dyn_to_big', 'dyn_neg'):
        name = NAMES[slot]
        rows = model['tables'].get(name)
        if rows is None:
            continue
        emit(script, 'DYN name=%s rows=%d first=0000000000000000 last=%016x gaps=0 '
                     'pairedNullRows=1 orphan=0' % (name, rows, rows))
        emit(script, 'K2 table=%s rows=%d first=0000000000000000 last=%016x dense=1'
             % (name, rows, rows))
    emit(script, 'DYNFAMILY prefix=BigRefList_ registered=2 absent=0')
    emit(script, 'DYNFAMILY prefix=FromBigRefList_ registered=1 absent=0')
    emit(script, 'RESULT: PASS orphanNull=0 leaked=0 k1Unmapped=0 fallbackWarnings=0')


for script, sargs in posts:
    if script == 'ReferencesWritePayload.java' and sargs[:1] == ['write']:
        stage_a(script, sargs[1])
        stage_b(script, sargs[1])
    elif script == 'ReferencesWritePayload.java' and sargs[:1] == ['read']:
        stage_c(script, sargs[1])
    elif script == 'TableDigest.java':
        digest(script, sargs)
    elif script == 'TableRawDigest.java':
        raw_digest(script, [name for name in sargs if name != 'storedkeys'])
    elif script == 'ReferencesInvariantProbe.java':
        probe(script, sargs)
    else:
        emit(script, 'RESULT: PASS smoke noop')
PY

# ---------------------------------------------------------------- stub: dbdump
cat >"$STUBS/smoke-dbdump.py" <<'PY'
import json
import os
import sys

MODE = os.environ.get('SMOKE_MODE', 'happy')
args = sys.argv[1:]
db = args[0]
args = args[1:]
dbdir = os.path.dirname(db)
model_path = os.path.join(dbdir, '.smoke-model.json')
model = json.load(open(model_path, encoding='utf-8')) if os.path.isfile(model_path) else {
    'tables': {}}
tables = model['tables']

if '--list' in args:
    for name in sorted(tables):
        key = '0x33' if name.endswith('#0') else '0x03'
        fields = '' if name.endswith('#0') else '2,5'
        print('%s\tver=1\troot=0\tkey=%s\tfields=%s\trows=%d\treader=ok'
              % (name, key, fields, tables[name]))
elif '--identity' in args:
    size = os.path.getsize(db)
    print('IDENTITY basename=%s bytes=%d fnv=%016x'
          % (os.path.basename(db), size, 0x1234 + size))
elif '--verify' in args:
    oracle = args[args.index('--verify') + 1]
    lines = [line.strip() for line in open(oracle, encoding='utf-8') if line.strip()]
    digests = [line for line in lines if line.startswith('DIGEST ')]
    for line in digests:
        print('VERIFY %s PASS' % line.split(' count=')[0][len('DIGEST '):])
    if MODE == 'verify-fail':
        print('VERIFY %s FAIL count 1700 != 1699' % digests[0].split(' count=')[0][7:])
        print('RESULT: FAIL')
        sys.exit(1)
    print('RESULT: PASS')
else:
    sys.exit(2)
PY

mk_wrapper() { # $1=wrapper $2=python
	printf '#!/usr/bin/env bash\nexec python3 %q "$@"\n' "$2" >"$1"
	chmod +x "$1"
}
mk_wrapper "$STUBS/headless" "$STUBS/smoke-headless.py"
mk_wrapper "$STUBS/dbdump" "$STUBS/smoke-dbdump.py"

make_fixture() { # $1=root
	local root=$1
	mkdir -p "$root/src/ls7-m1.rep/idata/00/~00000000.db" "$root/dll" "$root/evidence"
	printf 'SMOKEDB' >"$root/src/ls7-m1.rep/idata/00/~00000000.db/00000000.gbf"
	printf 'not-a-real-library' >"$root/dll/libghidra_native_db.so"
	python3 - "$root/src/ls7-m1.rep/idata/00/~00000000.db/.smoke-model.json" <<'PY'
import json
import sys
json.dump({'tables': {'FROM REFS': 32870, 'TO REFS': 18111,
                      'BigRefList_20000000003fcfa0': 1707,
                      'BigRefList_20000000003fcfa0#0': 1707}},
          open(sys.argv[1], 'w', encoding='utf-8'), indent=1, sort_keys=True)
PY
}

run_case() { # $1=mode $2=expected-exit $3=expected-grep $4=';'-separated required CHECK lines
	local mode=$1
	local want=$2
	local pattern=${3:-}
	local checks=${4:-}
	local root="$ROOT/$mode"
	make_fixture "$root"
	local log="$root/runner.log"
	SMOKE_MODE="$mode" SMOKE_SPEC="$SPEC" SMOKE_PROJECT=ls7-m1 \
	SMOKE_SRC_FROM=32870 SMOKE_SRC_TO=18111 \
	TAG=npp SOURCE_PROJECT="$root/src" PROGRAM=smoke.exe EVIDENCE="$root/evidence" \
	HEADLESS="$STUBS/headless" DBDUMP="$STUBS/dbdump" \
	DLL="$root/dll/libghidra_native_db.so" SCRIPTS="$TOOLS" \
	TABLE_SCRIPTS="$TABLE_SCRIPTS" PROBE_SCRIPTS="$PROBE_SCRIPTS" \
	WORK="$root/work" \
		bash "$TOOLS/run-ls7-references-writepair.sh" >"$log" 2>&1
	local rc=$?
	local verdict=PASS
	[ "$rc" -eq "$want" ] || verdict=FAIL
	if [ -n "$pattern" ] && ! grep -qE "$pattern" "$log"; then
		verdict=FAIL
	fi
	# Each required CHECK line must appear with the expected verdict: a scenario
	# that passes because some other check caught the defect is a broken scenario.
	if [ -n "$checks" ]; then
		local one
		while IFS= read -r one; do
			[ -n "$one" ] || continue
			grep -rqE "$one" "$root/evidence" || {
				verdict=FAIL
				echo "  missing check line: $one" >&2
			}
		done <<<"$(printf '%s' "$checks" | tr ';' '\n')"
	fi
	printf '%-18s exit=%d expected=%d %s\n' "$mode" "$rc" "$want" "$verdict"
	[ "$verdict" = PASS ] || {
		echo "--- $mode runner.log (tail) ---" >&2
		tail -25 "$log" >&2
		return 1
	}
}

STATUS=0
run_case happy 0 'LS7-M2-TOOLS: PASS' || STATUS=1
run_case digest-diff 1 'cross-leg main digests differ' || STATUS=1
run_case count-mismatch 1 'declared expectations not met' || STATUS=1
run_case counter-mismatch 1 'declared expectations not met' || STATUS=1
run_case verify-fail 1 'verify failed exit=1' || STATUS=1
run_case fallback 1 'fallbackWarnings is not 0' || STATUS=1
run_case missing-table 1 'declared expectations not met' || STATUS=1
run_case neg-baseline 1 'declared expectations not met' || STATUS=1
run_case from-delta 1 'declared expectations not met' || STATUS=1
run_case idx-absent 1 'declared expectations not met' || STATUS=1
# Layer isolation: each of the three inputs may turn only its own gate red.
run_case to-anchor-from 1 'declared expectations not met' \
	'CHECK stage-a-anchor-dyn_to_big FAIL .*refs=0 expected=1700 dir=from want=to;CHECK stage-a-anchors FAIL;CHECK stage-a-acct PASS;CHECK stage-a-shape PASS' || STATUS=1
run_case acct-only 1 'declared expectations not met' \
	'CHECK stage-a-acct FAIL;CHECK stage-a-anchors PASS;CHECK stage-a-shape PASS' || STATUS=1
run_case shape-only 1 'declared expectations not met' \
	'CHECK stage-a-shape FAIL;CHECK stage-a-anchors PASS;CHECK stage-a-acct PASS' || STATUS=1

# env-gap: an unusable dbdump must short-circuit to 3 before any leg runs.
root="$ROOT/env-gap"
make_fixture "$root"
SMOKE_MODE=happy SMOKE_SPEC="$SPEC" SMOKE_PROJECT=ls7-m1 \
TAG=npp SOURCE_PROJECT="$root/src" PROGRAM=smoke.exe EVIDENCE="$root/evidence" \
HEADLESS="$STUBS/headless" DBDUMP="$root/no-such-dbdump" \
DLL="$root/dll/libghidra_native_db.so" SCRIPTS="$TOOLS" \
TABLE_SCRIPTS="$TABLE_SCRIPTS" PROBE_SCRIPTS="$PROBE_SCRIPTS" WORK="$root/work" \
	bash "$TOOLS/run-ls7-references-writepair.sh" >"$root/runner.log" 2>&1
rc=$?
grep -q 'BLOCKED env-gap' "$root/runner.log" && [ "$rc" -eq 3 ] \
	&& printf '%-18s exit=%d expected=3 PASS\n' env-gap "$rc" \
	|| { printf '%-18s exit=%d expected=3 FAIL\n' env-gap "$rc"; STATUS=1; }

echo
if [ "$STATUS" -eq 0 ]; then
	echo "SMOKE: PASS ($ROOT)"
else
	echo "SMOKE: FAIL ($ROOT)" >&2
fi
exit "$STATUS"
