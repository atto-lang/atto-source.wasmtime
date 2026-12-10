#!/usr/bin/env python3
"""Execute the pinned scalar MIR reference and four actual model mutations."""
import hashlib
import pathlib
import subprocess
import sys

EXPECTED_BLOB = '5875d81d04b5f3d641e39ced799f660538bc877a'
EXPECTED_LEDGER = ['unsat'] * 4 + ['sat'] * 7
STATUS = '(define-fun ssa-status () Int (ite (distinct x sx) 1 (ite (distinct syraw sy) 2 0)))'
INPUT = '(define-fun syraw () Int (raw sub2 (ite dependent sx b) c))'
MUTANTS = (
    ('omit eager trap on constant return', STATUS,
     '(define-fun ssa-status () Int (ite (= result 0) 0 (ite (distinct x sx) 1 (ite (distinct syraw sy) 2 0))))', 2),
    ('reverse independent trap priority', STATUS,
     '(define-fun ssa-status () Int (ite dependent (ite (distinct x sx) 1 (ite (distinct syraw sy) 2 0)) (ite (distinct syraw sy) 2 (ite (distinct x sx) 1 0))))', 2),
    ('ignore first overflow', STATUS,
     '(define-fun ssa-status () Int (ite (distinct syraw sy) 2 0))', 2),
    ('wrong dependent input', INPUT,
     '(define-fun syraw () Int (raw sub2 b c))', 3),
)


def solve(model):
    result = subprocess.run(['z3', '-in'], input=model, text=True,
                            capture_output=True, timeout=60, check=True)
    ledger = result.stdout.split()
    if result.stderr.strip() or len(ledger) != len(EXPECTED_LEDGER) or any(
            item not in ('sat', 'unsat') for item in ledger):
        raise SystemExit(f'invalid solver transcript: {result.stdout!r}; {result.stderr!r}')
    return ledger


def main():
    if len(sys.argv) != 2:
        raise SystemExit('usage: check_scalar_mir_eager_mutants.py MODEL.smt2')
    raw = pathlib.Path(sys.argv[1]).read_bytes()
    blob = hashlib.sha1(b'blob ' + str(len(raw)).encode() + b'\0' + raw).hexdigest()
    if blob != EXPECTED_BLOB:
        raise SystemExit(f'model blob mismatch: {blob}')
    model = raw.decode('utf-8')
    if solve(model) != EXPECTED_LEDGER:
        raise SystemExit('baseline proof ledger mismatch')
    print('baseline: 4 UNSAT, 7 SAT')
    for name, old, new, obligation in MUTANTS:
        if model.count(old) != 1 or old == new:
            raise SystemExit(f'invalid mutation anchor: {name}')
        ledger = solve(model.replace(old, new, 1))
        if ledger[obligation] != 'sat':
            raise SystemExit(f'mutation survived: {name}: {ledger}')
        print(f'detected: {name} (obligation {obligation + 1})')
    print('4/4 actual reference-model mutations detected')


if __name__ == '__main__':
    main()
