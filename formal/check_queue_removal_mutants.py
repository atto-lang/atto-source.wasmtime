"""Exact abstract queue accounting proof replay; not Rust refinement."""
import hashlib
from pathlib import Path
import subprocess

raw = Path(__file__).with_name('QueueRemovalWidth.smt2').read_bytes()
if hashlib.sha1(f'blob {len(raw)}\0'.encode() + raw).hexdigest() != '255d007c62bc5e14267f5432bc9c246355cfaac7':
    raise SystemExit('model blob mismatch')
model = raw.decode('utf-8')
expected = ['unsat'] * 6 + ['sat'] * 6
mutants = [
    ('omit-cap-bound', 'admit', '(bvule bytes cap) ', '', 0),
    ('omit-entry-admission-bound', 'admit', '(bvult entries max_entries)', 'true', 1),
    ('omit-remove-entry-bound', 'remove-ok', '(bvugt entries zero) ', '', 2),
    ('omit-remove-byte-bound', 'remove-ok', '(bvuge bytes charge) ', '', 2),
    ('omit-ownership', 'remove-ok', ' owned ', ' ', 4),
    ('omit-live-actor', 'remove-ok', '(or (not claimed) actor_live)', 'true', 5),
]

def solve(source):
    p = subprocess.run(['z3', '-in', '-smt2'], input=source, text=True,
                       capture_output=True, check=True, timeout=60)
    out = p.stdout.splitlines()
    if p.stderr or len(out) != 12 or any(v not in ('sat', 'unsat') for v in out):
        raise SystemExit(f'invalid solver transcript: {p.stderr} {out}')
    return out

if solve(model) != expected:
    raise SystemExit('baseline mismatch')
for name, definition, before, after, idx in mutants:
    lines = model.splitlines(keepends=True)
    matches = [i for i, line in enumerate(lines) if line.startswith(f'(define-fun {definition} ')]
    if len(matches) != 1 or lines[matches[0]].count(before) != 1 or expected[idx] != 'unsat':
        raise SystemExit(f'invalid mutation: {name}')
    i = matches[0]
    lines[i] = lines[i].replace(before, after, 1)
    if solve(''.join(lines))[idx] != 'sat':
        raise SystemExit(f'undetected mutation: {name}')
    print(f'QUEUE_REMOVAL_MUTANT_DETECTED {name} query={idx+1}')
print('QUEUE_REMOVAL_REFERENCE_PASS statuses=84 mutants=6 ABSTRACT_ONLY')
