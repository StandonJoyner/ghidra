#!/usr/bin/env python3
"""Differential simulation for DB46 RC-2.

Two models, both written straight from the Java sources:

  J  FieldIndexTable.PrimaryKeyIterator      (Ghidra/Framework/DB/src/main/java/db/FieldIndexTable.java)
     on top of Table.LongDurationFieldKeyIterator
     (Ghidra/Framework/DB/src/main/java/db/Table.java:4411-4760) -- the Java oracle.

  N  NativePrimaryKeyIterator                (Ghidra/Framework/DB/src/main/java/db/NativePrimaryKeyIterator.java)
     on top of the kernel cursor of
     native/ghidra-native/src/db/btree/field_iter.rs (bounded open + next).

The row set is a sorted list of (value, pk) tuples. Both models are driven by the
same random direction script; any divergence is reported. Run: python3 sim.py
"""

import os
import random
import sys

# --------------------------------------------------------------------------- J

class JavaKeyIterator:
    """Table.LongDurationFieldKeyIterator: keys list + hasPrev/hasNext flags."""

    def __init__(self, keys, min_key, max_key, target):
        self.keys = keys
        self.min_key = min_key
        self.max_key = max_key
        self.has_prev = False
        self.has_next = False
        self.key = None
        self.key_index = -1
        self._initialize(target)

    def _initialize(self, target):
        self.has_next = False
        self.has_prev = False
        if not self.keys:
            return
        if target is None:
            target = self.min_key
        if target is None:
            self.key_index = 0
            self.key = self.keys[0]
            self.has_next = True
            return
        pos = 0
        while pos < len(self.keys) and self.keys[pos] < target:
            pos += 1
        if pos < len(self.keys) and self.keys[pos] == target:
            self.key_index = pos
            self.key = self.keys[pos]
            self.has_prev = True
            self.has_next = True
        else:
            self.key_index = pos
            if pos == len(self.keys):
                self.key_index = len(self.keys) - 1
                self.key = self.keys[self.key_index]
                self.has_prev = self.min_key is None or self.keys[self.key_index] >= self.min_key
                self.has_next = False
            else:
                self.has_next = self.max_key is None or self.keys[pos] <= self.max_key
                if not self.has_next:
                    self.key_index = pos - 1 if pos > 0 else -1
                    self.key = self.keys[self.key_index] if self.key_index >= 0 else None
                    self.has_prev = (self.key_index >= 0 and
                                     (self.min_key is None or self.key >= self.min_key))
                else:
                    self.key = self.keys[pos]
                    self.has_prev = (self.min_key is None or self.key >= self.min_key)

    def has_next_q(self):
        if not self.has_next and self.key_index >= 0:
            idx = self.key_index + 1
            if idx < len(self.keys):
                key = self.keys[idx]
                if self.max_key is None or key <= self.max_key:
                    self.key_index = idx
                    self.key = key
                    self.has_next = True
                    self.has_prev = False
        return self.has_next

    def has_prev_q(self):
        if not self.has_prev and self.key_index >= 0:
            idx = self.key_index - 1
            if idx >= 0:
                key = self.keys[idx]
                if self.min_key is None or key >= self.min_key:
                    self.key_index = idx
                    self.key = key
                    self.has_prev = True
                    self.has_next = False
        return self.has_prev

    def next(self):
        if self.has_next or self.has_next_q():
            self.has_next = False
            self.has_prev = True
            return self.key
        return None

    def previous(self):
        if self.has_prev or self.has_prev_q():
            self.has_next = True
            self.has_prev = False
            return self.key
        return None


class JavaPrimaryKeyIterator:
    """FieldIndexTable.PrimaryKeyIterator over the keys of one index table."""

    def __init__(self, keys, min_value, max_value, start_value, primary_key, after,
                 min_pk, max_pk):
        self.min = (min_value, min_pk) if min_value is not None else None
        self.max = (max_value, max_pk) if max_value is not None else None
        self.has_next = False
        self.has_prev = False
        self.key = None
        if after and start_value is None and max_value is None:
            # FieldKeyIterator(min,max,before=false): startKey = maxKey, else the
            # rightmost leaf's last key (Table.java:4347-4363).
            start = keys[-1] if keys else None
            self.iter = JavaKeyIterator(keys, self.min, self.max, start)
            if self.iter.has_next_q():
                self.iter.next()
        else:
            start = (start_value, primary_key) if start_value is not None else None
            self.iter = JavaKeyIterator(keys, self.min, self.max, start)
            if self.iter.has_next_q():
                f = self.iter.next()
                if not after or f != start:
                    self.iter.previous()

    def has_next_q(self):
        if self.has_next:
            return True
        while self.iter.has_next_q():
            self.has_prev = False
            self.key = self.iter.next()
            self.has_next = True
            break
        return self.has_next

    def has_prev_q(self):
        if self.has_prev:
            return True
        while self.iter.has_prev_q():
            self.has_next = False
            self.key = self.iter.previous()
            self.has_prev = True
            break
        return self.has_prev

    def next(self):
        if self.has_next_q():
            self.has_next = False
            return self.key
        return None

    def previous(self):
        if self.has_prev_q():
            self.has_prev = False
            return self.key
        return None


# --------------------------------------------------------------------------- N

class KernelCursor:
    """field_iter.rs: bounded open + next(), one step per call."""

    def __init__(self, rows, lower, upper, reverse):
        self.rows = rows
        self.lower = lower      # (key, inclusive)
        self.upper = upper      # (key, inclusive)
        self.reverse = reverse
        self.pos = self._start()

    def _admits_lower(self, key):
        if self.lower is None:
            return True
        bound, inclusive = self.lower
        return key >= bound if inclusive else key > bound

    def _admits_upper(self, key):
        if self.upper is None:
            return True
        bound, inclusive = self.upper
        return key <= bound if inclusive else key < bound

    def _start(self):
        if self.reverse:
            pos = len(self.rows)
            while pos > 0 and not self._admits_upper(self.rows[pos - 1]):
                pos -= 1
            return pos - 1
        pos = 0
        while pos < len(self.rows) and not self._admits_lower(self.rows[pos]):
            pos += 1
        return pos

    def next_key(self):
        while 0 <= self.pos < len(self.rows):
            key = self.rows[self.pos]
            self.pos += -1 if self.reverse else 1
            if self.reverse:
                if not self._admits_upper(key):
                    continue
                if not self._admits_lower(key):
                    self.pos = -1
                    return None
                return key
            if not self._admits_lower(key):
                continue
            if not self._admits_upper(key):
                self.pos = -1
                return None
            return key
        return None


class NativePrimaryKeyIterator:
    """NativePrimaryKeyIterator as patched by DB46 batch 2."""

    def __init__(self, rows, lower, upper, start, before):
        self.rows = rows
        self.lower = lower
        self.upper = upper
        self.start = start
        self.before = before
        self.cursor = None
        self.opened = False
        self.opened_ascending = False
        self.primed = False
        self.pending = None
        self.pending_ascending = before
        self.last_bytes = None
        self.last_ascending = False
        # Control switch: batch 1 walked to the neighbour on a turnaround.
        self.repeat_enabled = True

    # -- advance / position / take, one for one with the Java source ----------
    def advance(self, ascending):
        if self.pending is not None and self.pending_ascending == ascending:
            return True
        current = self.last_bytes
        current_ascending = self.last_ascending
        if self.pending is not None and not self.primed:
            current = self.pending
            current_ascending = self.pending_ascending
        if self.repeat_enabled and current is not None and ascending != current_ascending:
            self.pending = current
            self.pending_ascending = ascending
            return True
        if ascending != self.before and self.start is None and self.primed:
            return False
        self.pending = None
        if not self.opened and ascending != self.before and self.start is None:
            return False
        if not self.opened or self.opened_ascending != ascending:
            self.position(ascending)
        elif self.cursor is None:
            return False
        key = self.cursor.next_key()
        if key is None:
            self.cursor = None
            return False
        self.pending = key
        self.pending_ascending = ascending
        return True

    def position(self, ascending):
        self.cursor = None
        low = self.lower
        high = self.upper
        if self.last_bytes is not None:
            if ascending:
                low = (self.last_bytes, False)
            else:
                high = (self.last_bytes, False)
        elif self.start is not None:
            if ascending:
                low = (self.start, self.before)
            else:
                high = (self.start, not self.before)
        self.cursor = KernelCursor(self.rows, low, high, not ascending)
        self.opened = True
        self.opened_ascending = ascending

    def take(self):
        key = self.pending
        self.pending = None
        self.primed = False
        self.last_bytes = key
        self.last_ascending = self.pending_ascending
        return key

    # -- public surface ------------------------------------------------------
    def has_next_q(self):
        return self.advance(True)

    def has_prev_q(self):
        return self.advance(False)

    def next(self):
        return self.take() if self.advance(True) else None

    def previous(self):
        return self.take() if self.advance(False) else None


# --------------------------------------------------------------------------- harness

def bounds_of(rows, min_value, max_value, min_pk, max_pk):
    lower = ((min_value, min_pk), True) if min_value is not None else None
    upper = ((max_value, max_pk), True) if max_value is not None else None
    return lower, upper


def java_for(rows, min_value, max_value, start_value, primary_key, after, min_pk, max_pk):
    return JavaPrimaryKeyIterator(rows, min_value, max_value, start_value, primary_key, after,
                                  min_pk, max_pk)


def native_for(rows, min_value, max_value, start_value, primary_key, after, min_pk, max_pk):
    lower, upper = bounds_of(rows, min_value, max_value, min_pk, max_pk)
    start = (start_value, primary_key) if start_value is not None else None
    return NativePrimaryKeyIterator(rows, lower, upper, start, not after)


def legacy_for(rows, min_value, max_value, start_value, primary_key, after, min_pk, max_pk):
    """The batch-1 iterator: a turnaround reopens on the neighbour."""
    lower, upper = bounds_of(rows, min_value, max_value, min_pk, max_pk)
    start = (start_value, primary_key) if start_value is not None else None
    model = NativePrimaryKeyIterator(rows, lower, upper, start, not after)
    model.repeat_enabled = False
    return model


def run(model, script):
    """`script` holds 'N' (hasNext+next), 'P' (hasPrevious+previous) and the lone
    probes 'n' / 'p', which ask without consuming -- Java's probes prefetch and are
    observable, so the harness must drive them too."""
    out = []
    for step in script:
        if step == 'N':
            if not model.has_next_q():
                out.append("EXHAUSTED-UP")
                return out
            out.append(model.next())
        elif step == 'P':
            if not model.has_prev_q():
                out.append("EXHAUSTED-DOWN")
                return out
            out.append(model.previous())
        elif step == 'n':
            out.append(model.has_next_q())
        else:
            out.append(model.has_prev_q())
    return out


COMPARED = [0]


def compare(tag, rows, shapes, trials, rng, native=native_for):
    for _ in range(trials):
        for shape in shapes:
            script_len = rng.randint(1, 14)
            script = [rng.choice("NNNPPPnp") for _ in range(script_len)]
            j = run(java_for(rows, **shape), script)
            n = run(native(rows, **shape), script)
            COMPARED[0] += 1
            if j != n:
                print(f"MISMATCH {tag} shape={shape} script={script}")
                print(f"  java  = {j}")
                print(f"  native= {n}")
                return False
    return True


def main():
    rng = random.Random(20261220)
    trials = int(os.environ.get('TRIALS', '40'))
    ok = True
    for trial in range(6):
        value_count = rng.randint(2, 4)
        pk_count = rng.randint(1, 3)
        values = []
        for _ in range(value_count):
            v = rng.randint(-3, 3)
            values.append(v)
        rows = []
        pk = 0
        for v in values:
            for _ in range(rng.randint(1, pk_count)):
                rows.append((v, 1000 + pk))
                pk += 1
        rows.sort()
        min_pk, max_pk = -2**63, 2**63 - 1
        shapes = []
        lo, hi = rows[0][0], rows[-1][0]
        shapes.append(dict(min_value=None, max_value=None, start_value=None, primary_key=None,
                           after=True, min_pk=min_pk, max_pk=max_pk))
        shapes.append(dict(min_value=None, max_value=None, start_value=None, primary_key=None,
                           after=False, min_pk=min_pk, max_pk=max_pk))
        shapes.append(dict(min_value=lo, max_value=hi, start_value=lo, primary_key=min_pk,
                           after=False, min_pk=min_pk, max_pk=max_pk))
        shapes.append(dict(min_value=lo, max_value=hi, start_value=hi, primary_key=max_pk,
                           after=True, min_pk=min_pk, max_pk=max_pk))
        for value, key in rows:
            shapes.append(dict(min_value=None, max_value=None, start_value=value,
                               primary_key=min_pk, after=False, min_pk=min_pk, max_pk=max_pk))
            shapes.append(dict(min_value=None, max_value=None, start_value=value,
                               primary_key=max_pk, after=True, min_pk=min_pk, max_pk=max_pk))
            shapes.append(dict(min_value=None, max_value=None, start_value=value,
                               primary_key=key, after=False, min_pk=min_pk, max_pk=max_pk))
            shapes.append(dict(min_value=None, max_value=None, start_value=value,
                               primary_key=key, after=True, min_pk=min_pk, max_pk=max_pk))
        # Start values with no row of their own: the stream must land where the value
        # would be, exactly as the Java iterator does.
        for value in (lo - 1, hi + 1, lo + 0.5):
            for after in (False, True):
                for pk in (min_pk, max_pk):
                    shapes.append(dict(min_value=None, max_value=None, start_value=value,
                                       primary_key=pk, after=after, min_pk=min_pk,
                                       max_pk=max_pk))
        ok = compare(f"rows={rows}", rows, shapes, trials, rng) and ok
        if not ok:
            break
    print(f"COVERAGE: {COMPARED[0]} (row set x shape x script) comparisons")
    print("RESULT:", "PASS - java and native row sequences are identical" if ok else "FAIL")

    # Control: the batch-1 turnaround must be detected as divergent, otherwise the
    # harness proves nothing.
    rng = random.Random(20261220)
    rows = [(-1, 1000), (0, 1001), (1, 1002), (1, 1003)]
    shapes = [dict(min_value=None, max_value=None, start_value=None, primary_key=None,
                   after=False, min_pk=-2**63, max_pk=2**63 - 1)]
    control_ok = compare("control", rows, shapes, 20, rng, native=legacy_for)
    print("CONTROL:", "PASS - the batch-1 neighbour turnaround is detected as divergent"
          if not control_ok else "FAIL - harness is blind")
    return 0 if (ok and not control_ok) else 1


if __name__ == "__main__":
    sys.exit(main())
