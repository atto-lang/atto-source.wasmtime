"""Exact serialized terminal-drain model replay; not runtime refinement."""
import hashlib
from pathlib import Path
import subprocess

path = Path(__file__).with_name('terminal-drain-conservation.smt2')
raw = path.read_bytes()
sha = hashlib.sha1(f'blob {len(raw)}\0'.encode() + raw).hexdigest()
if sha != 'a545a63fec9c910b0687c6166755fb8146aaab01':
    raise SystemExit('model blob mismatch')
model = raw.decode('utf-8')
expected = ['unsat'] * 8 + ['sat'] * 5
mutants = [
    ('omit-receipt', 'and confirmed receipt (> amount 0)', 'and confirmed (> amount 0)', 4),
    ('omit-confirmation', 'and confirmed receipt (> amount 0)', 'and receipt (> amount 0)', 5),
    ('omit-bound', '(and confirmed receipt (> amount 0) (<= amount selected))', '(and confirmed receipt (> amount 0))', 6),
    ('omit-credit', '(ite admit (+ free amount) free)', 'free', 1),
    ('debit-peer', '(and admit (not lane))', 'admit', 2),
    ('no-debt-retirement', '(ite (and admit lane) (- b amount) b)', 'b', 1),
]

def solve(text):
    p = subprocess.run(['z3', '-in', '-smt2'], input=text, text=True,
                       capture_output=True, check=True, timeout=60)
    out = p.stdout.splitlines()
    if p.stderr or len(out) != len(expected) or any(v not in ('sat', 'unsat') for v in out):
        raise SystemExit(f'invalid solver transcript: {p.stderr} {out}')
    return out

if solve(model) != expected:
    raise SystemExit('baseline mismatch')
for name, before, after, idx in mutants:
    if model.count(before) != 1 or expected[idx] != 'unsat':
        raise SystemExit(f'invalid mutation: {name}')
    if solve(model.replace(before, after, 1))[idx] != 'sat':
        raise SystemExit(f'undetected mutation: {name}')
    print(f'TERMINAL_DRAIN_MUTANT_DETECTED {name} query={idx+1}')
print('TERMINAL_DRAIN_REFERENCE_PASS statuses=91 mutants=6 ABSTRACT_ONLY')
