"""Replay real formula edits in the serialized queue models, not Rust refinement."""
import hashlib
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parent
MODELS = [
    ('tenant-queue-sequence-width.smt2', '7b763bbe3abdb9d16e8577bf1093b03a6175f6f5', 6, 3, [
        ('wrap', '(ite (= x limit) x (bvadd x one))', '(bvadd x one)', 1),
        ('omit-generation', '(and (= a c) (= b d))', '(= b d)', 4),
        ('omit-sequence', '(and (= a c) (= b d))', '(= a c)', 3),
    ]),
    ('tenant-queue-retirement.smt2', '0aa661cd14bcc7ccc40be914b2ff710607ce25a9', 8, 3, [
        ('omit-queued-debt', '(and (= p 1) (= e 6) (= (+ q r) 0))', '(and (= p 1) (= e 6) (= r 0))', 3),
        ('omit-running-debt', '(and (= p 1) (= e 6) (= (+ q r) 0))', '(and (= p 1) (= e 6) (= q 0))', 3),
        ('admit-after-close', '(and (= p 0) (= e 0))', '(and (< p 2) (= e 0))', 2),
        ('ignore-ticket', '(and (< p 2) (= e 2) (> r 0) (= ticket g))', '(and (< p 2) (= e 2) (> r 0))', 6),
        ('early-fault-retire', '(ite (= (+ q r) 0) 2 1)', '2', 1),
    ]),
]


def solve(source, count):
    proc = subprocess.run(['z3', '-in', '-smt2'], input=source, text=True,
                          capture_output=True, check=True, timeout=60)
    out = proc.stdout.splitlines()
    if proc.stderr or len(out) != count or any(x not in ('sat', 'unsat') for x in out):
        raise RuntimeError(f'invalid solver transcript: {proc.stderr} {out}')
    return out


statuses = detected = 0
for filename, pin, unsat, sat, mutants in MODELS:
    raw = (ROOT / filename).read_bytes()
    if hashlib.sha1(f'blob {len(raw)}\0'.encode() + raw).hexdigest() != pin:
        raise RuntimeError('model blob mismatch: ' + filename)
    model = raw.decode('utf-8')
    expected = ['unsat'] * unsat + ['sat'] * sat
    if solve(model, len(expected)) != expected:
        raise RuntimeError('baseline mismatch: ' + filename)
    statuses += len(expected)
    for name, old, new, index in mutants:
        if model.count(old) != 1 or expected[index] != 'unsat':
            raise RuntimeError('invalid mutation: ' + name)
        if solve(model.replace(old, new, 1), len(expected))[index] != 'sat':
            raise RuntimeError('mutation survived: ' + name)
        statuses += len(expected)
        detected += 1
        print(f'TENANT_QUEUE_MUTANT_DETECTED {filename} {name} query={index + 1}')
if (statuses, detected) != (102, 8):
    raise RuntimeError('incomplete census')
print('TENANT_QUEUE_MUTATION_REFERENCE_PASS statuses=102 mutants=8 ABSTRACT_ONLY')
