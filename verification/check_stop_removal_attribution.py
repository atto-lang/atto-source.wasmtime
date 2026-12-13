"""Check labelled STOP removal obligations independently of trace length."""
import runpy
from itertools import product
from pathlib import Path

oracle = runpy.run_path(str(Path(__file__).with_name('bounded_stop_trace_lengths.py')))


def check(omit=None, swap=None):
    states = own_count = other_count = 0
    for s in product(range(5), range(5), range(9), range(9), range(5), range(5), range(2)):
        if not oracle['valid'](s):
            continue
        q, r, d, o, w, p, u = s
        actual = []
        for label, t in oracle['edges'](s):
            if label == omit:
                continue
            if label == swap:
                t = (q-1, r, d+(label == 'remove-other'), o+(label == 'remove-own'), w, p, u)
            if label in ('remove-own', 'remove-other'):
                actual.append((label, t))
        expected = []
        if q > 0 and u == 1:
            expected.append(('remove-own', (q-1, r, d+1, o, w, p, u)))
            own_count += 1
        if q > 0:
            expected.append(('remove-other', (q-1, r, d, o+1, w, p, u)))
            other_count += 1
        if sorted(actual) != sorted(expected):
            raise ValueError(('removal attribution mismatch', s, actual, expected))
        states += 1
    if states != 4235 or not own_count or not other_count:
        raise RuntimeError(('incomplete census', states, own_count, other_count))
    return states, own_count, other_count


def main():
    print('STOP_REMOVAL_ATTRIBUTION_PASS', check())
    for label in ('remove-own', 'remove-other'):
        for kind in ('omit', 'swap'):
            try:
                check(**{kind: label})
            except ValueError as exc:
                print('STOP_REMOVAL_MUTANT_DETECTED', kind, label, exc)
            else:
                raise RuntimeError(('undetected mutation', kind, label))
    print('STOP_REMOVAL_ATTRIBUTION_4_MUTANTS_ABSTRACT_ONLY')


if __name__ == '__main__':
    main()
