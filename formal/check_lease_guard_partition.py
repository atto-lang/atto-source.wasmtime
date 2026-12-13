"""Replay the abstract lease guard partition with actual formula mutations."""
import hashlib
from pathlib import Path
import subprocess

raw = Path(__file__).with_name('LeaseGuardPartition.smt2').read_bytes()
if hashlib.sha1(f'blob {len(raw)}\0'.encode() + raw).hexdigest() != '3dcb59d0085f26279ad40a6d9142b5f7997e7b13':
    raise SystemExit('model blob mismatch')
model = raw.decode('utf-8')
expected = ['unsat'] * 10 + ['sat'] * 4
mutants = [
    ('ignore-watermark', 'clock-ok', '(>= now watermark)', 'true', 0),
    ('allow-negative-clock', 'clock-ok', '(>= now 0)', 'true', 1),
    ('claim-settled', 'claim-ok', '(= settled 0)', 'true', 2),
    ('claim-before-expiry', 'claim-ok', '(<= deadline now)', 'true', 3),
    ('complete-at-expiry', 'complete-ok', '(< now deadline)', '(<= now deadline)', 4),
    ('accept-foreign-token', 'complete-ok', '(= token epoch)', 'true', 5),
    ('accept-zero-token', 'complete-ok', '(>= token 1)', 'true', 5),
    ('renew-without-extension', 'renew-ok', '(< deadline proposed)', '(<= deadline proposed)', 6),
    ('claim-zero-ttl', 'claim-ok', '(>= ttl 1)', 'true', 8),
    ('renew-without-authority', 'renew-ok', 'and complete-ok', 'and true', 9),
]

def solve(source):
    proc = subprocess.run(['z3', '-in', '-smt2'], input=source, text=True,
                          capture_output=True, check=True, timeout=60)
    result = proc.stdout.splitlines()
    if proc.stderr or len(result) != len(expected) or any(x not in ('sat', 'unsat') for x in result):
        raise SystemExit(f'invalid solver transcript: {proc.stderr} {result}')
    return result

if solve(model) != expected:
    raise SystemExit('baseline mismatch')
for name, definition, old, new, index in mutants:
    lines = model.splitlines(keepends=True)
    matches = [i for i, line in enumerate(lines) if line.startswith(f'(define-fun {definition} ')]
    if len(matches) != 1 or lines[matches[0]].count(old) != 1 or expected[index] != 'unsat':
        raise SystemExit(f'invalid mutation: {name}')
    i = matches[0]
    lines[i] = lines[i].replace(old, new, 1)
    if solve(''.join(lines))[index] != 'sat':
        raise SystemExit(f'undetected mutation: {name}')
    print(f'LEASE_GUARD_MUTANT_DETECTED {name} query={index + 1}')
print('LEASE_GUARD_PARTITION_PASS statuses=154 mutants=10 ABSTRACT_ONLY')
